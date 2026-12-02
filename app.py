"""Meeting Translator: desktop app.

  python app.py        (or start.bat / the packaged MeetingTranslator.exe)

Listen: what others say in the meeting -> captions (and optionally a voice in your headphones).
Speak:  what you say -> a translated voice on the virtual mic (and captions to check yourself).
"""
from __future__ import annotations

import itertools
import json
import os
import queue
import re
import subprocess
import sys
import threading
import tkinter as tk
from functools import partial
from pathlib import Path
from tkinter import filedialog, messagebox, simpledialog, ttk

import time
import webbrowser

from mt import (approute, audio, keystore, linetrans, pitch, proc_capture, session, settings, soniox, usage, volume,
                winutil)
from mt.usagewin import UsageWindow
from mt.overlay import PRESETS, CaptionOverlay
from mt.toast import Toast
from mt.echoguard import EchoGate
from mt.transcript import Transcript
from mt import noteswin
from mt.noteswin import NotesWindow
from mt.transcriptwin import TranscriptWindow

APP = "Meeting Translator"
LANGS = ["vi", "en", "ja", "ko", "zh", "fr", "de", "es", "th", "id"]
SRC_LANGS = ["auto"] + LANGS  # auto: detect who speaks what
SILENT_LEVEL = 0.2  # ~ -48 dBFS: below this the input counts as silence
SILENT_HINT_S = 12  # warn after this long without any sound
FINALIZE_PAUSE = 0.3  # listen: close a phrase at a 0.3 s pause -> captions ~2 s behind at worst, not ~4 s
DEFAULT = "(mặc định của Windows)"
NO_VOICE = "(không phát)"
NAMES = {"listen": "Nghe", "speak": "Nói"}
SRC_SYSTEM = "Toàn bộ âm thanh của máy (khuyên dùng)"
# only on Windows without per-app capture (older than build proc_capture.MIN_BUILD): what the default
# speakers play. Elsewhere not offered (it hears the translated voice too); a saved "device" means "system"
SRC_SPEAKERS = "Âm thanh phát ra loa mặc định của Windows"
SRC_CABLE = "Qua cáp ảo: "  # + the cable's recording end; the meeting app / browser plays into its other end
NO_PROFILE = "(không dùng)"
SPEAK_MODE_LABELS = {"real": "Giọng thật (không dịch)", "key": "Dịch khi giữ phím",
                     "always": "Luôn sẵn sàng dịch"}

# palette
BG, CARD, BORDER = "#f3f4f6", "#ffffff", "#e5e7eb"
TEXT, MUTED = "#111827", "#6b7280"
ACCENT, ACCENT_HOVER = "#2563eb", "#1d4ed8"
SUCCESS, DANGER, WARN = "#16a34a", "#dc2626", "#b45309"
SCROLL_PAGE_H = 560  # visible height of a scrolling tab
INDENT = 112  # aligns hints and switches under the slider track (label column + gap)
PITCH_LOGS_KEPT = 20  # logs/pitch-*.log: one per app run, older ones removed

LANG_NAMES = {"auto": "Tự nhận biết", "vi": "Tiếng Việt", "en": "Tiếng Anh", "ja": "Tiếng Nhật", "ko": "Tiếng Hàn",
              "zh": "Tiếng Trung", "fr": "Tiếng Pháp", "de": "Tiếng Đức", "es": "Tiếng Tây Ban Nha",
              "th": "Tiếng Thái", "id": "Tiếng Indonesia"}


_PROVIDER_UI = (  # engine messages name their provider (logs, stderr); the app's UI stays generic
    (re.compile(r"\b[\w.-]*soniox\.com\S*", re.I), "máy chủ dịch"),
    (re.compile(r"\bSoniox STT\b"), "Dịch vụ dịch (nhận dạng)"),
    (re.compile(r"\bSoniox TTS\b"), "Dịch vụ dịch (đọc giọng)"),
    (re.compile(r"\bSoniox\b", re.I), "Dịch vụ dịch"),
)


def ui_text(text) -> str:
    """An engine message as shown in the app: provider names replaced by generic words."""
    text = str(text)
    for pat, repl in _PROVIDER_UI:
        text = pat.sub(repl, text)
    return text


VIRTUAL_MIC_WORDS = ("cable", "virtual", "voicemeeter", "vb-audio")


def is_virtual_mic(out: str) -> bool:
    """The speak output is a virtual cable the meeting app uses as its mic (not real speakers,
    where your own voice would just echo in the room)."""
    return any(w in (out or "").lower() for w in VIRTUAL_MIC_WORDS)


def parse_translation_terms(text: str) -> list[dict]:
    """ "rent roll, cap rate = tỷ suất vốn hoá" -> [{source, target}, ...]; a bare term maps to itself
    (kept untranslated)."""
    out = []
    for part in re.split(r"[,;\n]", text or ""):
        src, _, dst = part.partition("=")
        src, dst = src.strip(), dst.strip()
        if src:
            out.append({"source": src, "target": dst or src})
    return out


def split_terms(text: str) -> list[str]:
    """The keywords box: one term per comma or per line."""
    return [t.strip() for t in re.split(r"[,\n]", text or "") if t.strip()]


def fmt_duration(secs: float) -> str:
    """Meeting timer text: 0:05:09, 1:23:45."""
    s = max(0, int(secs))
    return f"{s // 3600}:{s // 60 % 60:02d}:{s % 60:02d}"


def lang_label(code: str) -> str:
    return LANG_NAMES[code] if code == "auto" else f"{LANG_NAMES[code]} ({code})" if code in LANG_NAMES else code


def lang_code(label: str) -> str:
    for c in LANG_NAMES:
        if lang_label(c) == label:
            return c
    return label

TIPS = """\
TRƯỚC CUỘC HỌP
• Cài VB-Audio Virtual Cable. App tự chuyển micro của Teams/Zoom/trình duyệt sang "CABLE Output" khi dịch \
(hoặc tự chọn Microphone = "CABLE Output" trong ứng dụng họp), và hạ khử ồn (noise suppression) xuống Thấp để giọng dịch không bị méo.
• Chọn hoặc tạo Hồ sơ cho cuộc họp (ngôn ngữ, từ khoá, vị trí phụ đề) ở đầu cửa sổ.
• Thêm từ khoá riêng (tên người, sản phẩm, viết tắt) vào ô "Từ khoá" ở tab Giọng dịch.
• Nói với mọi người là bạn dùng dịch máy và giọng dịch trễ khoảng 2–4 giây.

TRONG CUỘC HỌP
• Chế độ "Dịch khi giữ phím": chỉ khi giữ phím (mặc định Ctrl phải) lời bạn mới được dịch, \
thả phím là cuộc họp nghe giọng thật của bạn.
• Nói câu ngắn, rõ: câu chỉ được dịch khi bạn nói xong.
• Muốn tự nói tiếng Anh: bấm Ctrl+Alt+V để chuyển sang giọng thật, bấm lại để quay về chế độ dịch.
• Họp với người nhiều nước (vd. Hàn và Mỹ): ở chiều Nói, mục "Phím đổi ngôn ngữ", chọn Tiếng Anh \
cho Ctrl+Alt+1 và Tiếng Hàn cho Ctrl+Alt+2. Khi họp bấm phím của ngôn ngữ người nghe là giọng dịch \
đổi ngay, không phải chờ kết nối lại.
• Đừng nói tiếp khi giọng dịch của bạn chưa đọc xong, nếu không người nghe sẽ bị dồn câu.
• Phụ đề che nội dung đang chia sẻ? Giữ Ctrl rồi kéo phụ đề sang chỗ khác (Ctrl+Alt+E để đổi cả cỡ khung), hoặc chọn \
"Trên giữa" / "Cột bên phải" ở tab Phụ đề.
• Giọng dịch chậm dần: tăng "Tốc độ đọc" ở thẻ Nghe (Ctrl+Alt+↑) hoặc "Đuổi kịp".
• Đóng cửa sổ, app vẫn chạy dưới khay hệ thống (góc phải thanh tác vụ).

SAU CUỘC HỌP
• Tab Biên bản: mở bản ghi hai chiều, hoặc bấm "Tóm tắt biên bản" để có \
tóm tắt, quyết định và việc cần làm.

PHÍM TẮT (dùng được cả khi đang ở cửa sổ họp)
  Ctrl+Alt+S   Bắt đầu / Dừng dịch (phím mặc định, đổi ở tab Cài đặt)
  Ctrl+Alt+P   Tạm dừng / Tiếp tục: giữ nguyên biên bản và đồng hồ, không tính phí lúc dừng (đổi được)
  Ctrl+Alt+V   Chuyển giữa giọng thật và chế độ dịch (chiều Nói)
  Ctrl+Alt+1/2/3  Dịch lời bạn sang ngôn ngữ đã gán cho phím đó (chiều Nói; đổi phím ở thẻ Nói)
  Ctrl+Alt+C   Ẩn / hiện tất cả phụ đề
  Ctrl+Alt+E   Chỉnh vị trí phụ đề (kéo thả), bấm lại để khoá (đổi được ở tab Cài đặt)
  Giữ Ctrl     Kéo phụ đề đi chỗ khác ngay, không cần bật chỉnh vị trí
  Ctrl+Alt+↑/↓ Tăng / giảm tốc độ đọc giọng dịch bạn nghe (chiều Nghe)

• Token AI đã dùng: nút "Xem thống kê token" ở tab Cài đặt: chi phí ước tính, token và phút âm thanh họp theo từng tính năng, model, lượt hỏi lại và lỗi. Nút "Bảng giá" để sửa giá khi nhà cung cấp đổi giá.

Lưu ý: âm thanh cuộc họp được gửi tới dịch vụ dịch trên đám mây để dịch, và biên bản được gửi tới \
nhà cung cấp AI bạn chọn (Anthropic, OpenAI, Google, DeepSeek hoặc OpenRouter) khi bạn bấm tóm tắt. \
Câu họp bị nghe nhầm ngôn ngữ được gửi cho AI nhanh nhất có khoá để dịch lại (tắt ở tab Cài đặt, mục "Dịch lại bằng AI câu bị nghe nhầm ngôn ngữ"). Kiểm tra quy định bảo mật và NDA của khách hàng trước khi dùng.
Cách lấy và nhập khoá DeepSeek: tab Cài đặt, nút "Hướng dẫn" cạnh ô Khoá DeepSeek.
"""

DEEPSEEK_URL = "https://platform.deepseek.com"
DEEPSEEK_GUIDE = """DeepSeek là một lựa chọn rẻ cho Tóm tắt biên bản. Chỉ cần làm một lần.

TẠO TÀI KHOẢN VÀ NẠP TIỀN
1. Bấm "Mở trang DeepSeek" ở dưới (platform.deepseek.com), đăng ký hoặc đăng nhập.
2. Vào mục Top up để nạp tiền. API của DeepSeek trả trước: chưa nạp thì app báo "Tài khoản DeepSeek đã hết tiền/credit". Mỗi lần tóm tắt chỉ tốn rất ít, nạp mức thấp nhất là dùng được lâu. Bảng giá: api-docs.deepseek.com, mục Models & Pricing.

TẠO KHOÁ API
3. Vào mục API keys, bấm "Create new API key", đặt tên dễ nhớ (vd. meeting-translator).
4. Sao chép khoá (bắt đầu bằng "sk-"). DeepSeek chỉ hiện khoá một lần: nếu làm mất, xoá khoá đó và tạo khoá mới.

NHẬP VÀO APP
5. Tab Cài đặt, thẻ "Khoá API": dán vào ô "Khoá DeepSeek" rồi bấm "Lưu khoá". Khoá được lưu trong Windows Credential Manager, không ghi ra file.
6. Tóm tắt biên bản: ở thẻ "Tóm tắt biên bản" chọn DeepSeek. Để trống ô Model thì app dùng deepseek-v4-pro.

KHI GẶP LỖI
• "Khoá DeepSeek không hợp lệ": dán lại khoá (không thừa khoảng trắng) rồi bấm "Lưu khoá".
• "đã hết tiền/credit": nạp thêm ở mục Top up.
• "không tìm thấy model": DeepSeek đã đổi tên model. Để trống ô Model, hoặc ghi tên mới theo api-docs.deepseek.com.
• "đang giới hạn tần suất", hoặc dịch rất chậm: DeepSeek hay quá tải giờ cao điểm, thử lại sau ít phút.

LƯU Ý BẢO MẬT
DeepSeek lưu dữ liệu trên máy chủ ở Trung Quốc: biên bản bạn tóm tắt được gửi tới đó; khi DeepSeek là AI duy nhất có khoá, câu họp bị nghe nhầm ngôn ngữ cũng được gửi tới đó để dịch lại (tắt ở tab Cài đặt). Đừng dùng cho nội dung mật, hoặc khi quy định của công ty hay NDA của khách hàng không cho phép; khi đó hãy chọn nhà cung cấp khác.
"""


# the app's own fixed global hotkeys; the others are the user's choice (tab Cài đặt, thẻ Nói)
FIXED_HOTKEYS = ("Ctrl+Alt+V", "Ctrl+Alt+C", "Ctrl+Alt+Up", "Ctrl+Alt+Down")
# start / stop and pause: the meeting's own keys, the user's choice (tab Cài đặt)
RUN_HOTKEYS = ("run_hotkey", "pause_hotkey", "edit_hotkey")
HOTKEY_LABELS = {"run_hotkey": "Bắt đầu / Dừng dịch", "pause_hotkey": "Tạm dừng / Tiếp tục",
                 "edit_hotkey": "Chỉnh vị trí phụ đề"}
# speak: one key per language slot (settings.Direction.quick_langs)
LANG_HOTKEYS = tuple(f"lang{i + 1}_hotkey" for i in range(settings.QUICK_LANGS))
HOTKEY_LABELS |= {k: f"Dịch lời tôi sang ngôn ngữ {i + 1}" for i, k in enumerate(LANG_HOTKEYS)}
HOTKEY_LABELS["transcript_hotkey"] = "Bật / ẩn Transcript trực tiếp"
HOTKEY_LABELS["notes_hotkey"] = "Bật / ẩn Ghi chú"
# hotkeys added after people had already chosen keys: turned off, not taking a key over, on a clash
# (Ctrl+Alt+P for pause was free before; start/stop and edit were fixed keys, listed for safety)
NEWER_HOTKEYS = (*LANG_HOTKEYS, *RUN_HOTKEYS, "transcript_hotkey", "notes_hotkey")


def app_dir() -> Path:
    return Path(sys.executable).parent if getattr(sys, "frozen", False) else Path(__file__).parent


def app_icon() -> Path:
    """assets/app.ico: bundled next to the code in the .exe build (sys._MEIPASS), in the repo otherwise."""
    return Path(getattr(sys, "_MEIPASS", Path(__file__).parent)) / "assets" / "app.ico"


def load_env():
    """KEY=VALUE lines from .env next to the app, then Windows Credential Manager."""
    for f in (app_dir() / ".env", settings.path().parent / ".env"):
        if f.exists():
            for line in f.read_text(encoding="utf-8").splitlines():
                if "=" in line and not line.lstrip().startswith("#"):
                    k, v = line.split("=", 1)
                    os.environ.setdefault(k.strip(), v.strip().strip("\"'"))
    keystore.load_into_env()


def slider_image(frac: float, w: int, h: int, pad: int, scale: float, bg: str, ss: int = 4):
    """Track and thumb drawn 4x larger and scaled down (smooth edges, see switch_image)."""
    from PIL import Image, ImageDraw
    W, H, P = w * ss, h * ss, pad * ss
    im = Image.new("RGB", (W, H), bg)
    d = ImageDraw.Draw(im)
    y, t = H / 2, max(2, round(2 * scale)) * ss  # track half-thickness
    x = P + frac * (W - 2 * P)
    d.rounded_rectangle((P - t, y - t, W - P + t, y + t), radius=t, fill="#d1d5db")
    d.rounded_rectangle((P - t, y - t, max(P + t, x), y + t), radius=t, fill=ACCENT)
    r, b = P, max(2, round(2 * scale)) * ss  # thumb radius, border
    d.ellipse((x - r, y - r, x + r, y + r), fill=ACCENT)
    d.ellipse((x - r + b, y - r + b, x + r - b, y + r - b), fill="#ffffff")
    return im.resize((w, h), Image.LANCZOS)


class Slider(tk.Canvas):
    """A thin horizontal slider: a click or drag anywhere on it sets the value under the pointer.
    (ttk.Scale's default is to step by 1 on a trough click, which on a 0.1-1.0 range jumps to an end.)"""
    PAD, H = 8, 24  # at 96 dpi; PAD is half the thumb: both ends stay reachable

    def __init__(self, parent, var: tk.DoubleVar, lo: float, hi: float, command, bg: str = CARD):
        scale = max(1.0, parent.winfo_fpixels("1i") / 96)
        super().__init__(parent, height=round(self.H * scale), bg=bg, highlightthickness=0, cursor="hand2")
        self.var, self.lo, self.hi, self.command = var, lo, hi, command
        self.scale, self._bg, self._img = scale, bg, None
        self.PAD = round(self.PAD * scale)
        self.bind("<Configure>", lambda _e: self._draw())
        self.bind("<Button-1>", self._follow)
        self.bind("<B1-Motion>", self._follow)
        var.trace_add("write", lambda *_: self._draw())

    def get(self) -> float:
        return float(self.var.get())

    def _follow(self, e):
        w = max(1, self.winfo_width())
        frac = min(1.0, max(0.0, (e.x - self.PAD) / max(1, w - 2 * self.PAD)))
        self.var.set(self.lo + frac * (self.hi - self.lo))
        self.command(self.get())

    def _draw(self):
        if not self.winfo_exists():
            return
        from PIL import ImageTk
        w = self.winfo_width()
        if w <= 2 * self.PAD:  # not laid out yet (a page that scrolls starts 1 px wide): drawn on <Configure>
            return
        frac = min(1.0, max(0.0, (self.get() - self.lo) / (self.hi - self.lo)))
        self._img = ImageTk.PhotoImage(slider_image(frac, w, round(self.H * self.scale), self.PAD,
                                                    self.scale, self._bg), master=self)
        self.delete("all")
        self.create_image(0, 0, image=self._img, anchor="nw")


class WrapBox(tk.Text):
    """A box for a long list (keywords, terms): the text wraps, Enter starts a new line, and the box
    grows with its text from min_rows up to max_rows (then it scrolls). Its text is kept in `var`
    both ways; on_done runs when it loses the focus."""

    def __init__(self, parent, var: tk.StringVar, on_done, min_rows: int = 2, max_rows: int = 8):
        super().__init__(parent, height=min_rows, wrap="word", font=("Segoe UI", 10), relief="flat", bg="#ffffff",
                         fg=TEXT, insertbackground=TEXT, padx=6, pady=4, borderwidth=0, undo=True,
                         highlightthickness=1, highlightbackground="#d1d5db", highlightcolor=ACCENT)
        self.var, self.min_rows, self.max_rows = var, min_rows, max_rows
        self._syncing = False
        self.insert("1.0", var.get())
        self.edit_modified(False)
        self.edit_reset()  # Ctrl+Z does not empty the box
        var.trace_add("write", self._from_var)
        self.bind("<<Modified>>", self._changed)
        self.bind("<FocusOut>", lambda _e: on_done())
        self.bind("<Configure>", lambda _e: self._fit())

    def _from_var(self, *_):
        if not self._syncing and self.get("1.0", "end-1c") != self.var.get():
            self.delete("1.0", "end")
            self.insert("1.0", self.var.get())

    def _changed(self, _e=None):
        if not self.edit_modified():
            return
        self.edit_modified(False)
        self._syncing = True
        try:
            self.var.set(self.get("1.0", "end-1c"))
        finally:
            self._syncing = False
        self._fit()

    def _fit(self):
        try:
            rows = self.count("1.0", "end", "displaylines")
        except tk.TclError:
            return
        if isinstance(rows, tuple):
            rows = rows[0]
        rows = max(self.min_rows, min(self.max_rows, rows or 1))
        if int(self.cget("height")) != rows:
            self.configure(height=rows)


class HotkeyField(ttk.Button):
    """Shows one of the user's hotkeys. Click it, then press the new keys: Esc keeps the old one,
    Delete or Backspace turns it off. While it listens the global hotkeys are off, or pressing the
    current combination would run it instead of reaching this window."""

    def __init__(self, parent, app: "App", key: str, msg: ttk.Label, width: int = 15):
        super().__init__(parent, width=width, style="Tool.TButton", command=self.listen)
        self.app, self.key, self.listening = app, key, False
        self._msg = msg  # where its messages go
        self.show()
        self.bind("<KeyPress>", self._key)
        self.bind("<FocusOut>", lambda _e: self.stop())

    @property
    def msg(self) -> ttk.Label:
        return self._msg

    def show(self):
        self.configure(text=getattr(self.app.cfg, self.key) or "Tắt")

    def listen(self):
        if self.listening:
            return
        self.listening = True
        if self.app.hotkeys:
            self.app.hotkeys.stop()
            self.app.hotkeys = None
        self.configure(text="Bấm phím…")
        self.msg.configure(text="Bấm tổ hợp phím mới · Esc: giữ phím cũ · Delete: tắt phím này",
                                      foreground=MUTED)
        self.focus_set()

    def stop(self, spec: str | None = None):
        if not self.listening:
            return
        self.listening = False
        if spec is None:  # cancelled (Esc, or clicked elsewhere)
            self.msg.configure(text="")
            self.app._start_hotkeys()
        else:
            self.app.set_hotkey(self.key, spec)
        self.show()

    def _key(self, e):
        if not self.listening:
            return None
        vk = e.keycode
        if vk in winutil.MODIFIER_VKS:
            return "break"  # wait for the key that goes with them
        if winutil.IS_WIN:
            mods = winutil.mods_down()
        else:
            mods = ((winutil.MOD_CONTROL if e.state & 0x4 else 0) | (winutil.MOD_SHIFT if e.state & 0x1 else 0)
                    | (winutil.MOD_ALT if e.state & 0x8 else 0))
        if not mods and vk == 0x1B:  # Esc
            self.stop()
        elif not mods and vk in (0x08, 0x2E):  # Backspace, Delete
            self.stop("")
            self.msg.configure(text=f"Đã tắt phím “{HOTKEY_LABELS[self.key]}”.", foreground=MUTED)
        else:
            spec = winutil.hotkey_spec(mods, vk)
            problem = self.app.hotkey_conflict(self.key, spec) if spec else "Không dùng được phím này làm phím tắt."
            if problem:  # keep listening for another try
                self.msg.configure(text=problem, foreground="#b91c1c")
            else:
                self.stop(spec)
                if self.app.hotkeys and spec in self.app.hotkeys.failed:
                    self.msg.configure(text=f"{spec} đang bị app khác (hoặc Windows) dùng: chọn phím khác.",
                                                  foreground="#b91c1c")
                else:
                    self.msg.configure(text=f"Đã đặt {spec}.", foreground=MUTED)
        return "break"


class CompactBar(tk.Toplevel):
    """The small floating bar: start / stop, state, and a button back to the full window.
    Sits at the top right of the screen until dragged somewhere else."""
    W, H, MARGIN = 440, 46, 12

    def __init__(self, app: "App"):
        super().__init__(app.root)
        self.app = app
        self.withdraw()
        self.overrideredirect(True)
        self.attributes("-topmost", True)
        self.configure(bg=BORDER)
        body = ttk.Frame(self, style="Card.TFrame", padding=(8, 6))
        body.pack(fill="both", expand=True, padx=1, pady=1)
        self.handle = ttk.Label(body, text="⋮", style="Hint.TLabel", font=("Segoe UI", 14), cursor="fleur")
        self.handle.pack(side="left", padx=(0, 6))
        self.run = ttk.Button(body, text="▶  Bắt đầu", style="Compact.TButton", command=app.toggle_run)
        self.run.pack(side="left")
        self.pause = ttk.Button(body, text="⏸", style="Tool.TButton", width=3, command=app.toggle_pause)
        self.state = ttk.Label(body, text="", style="Dot.TLabel", cursor="fleur", width=12)
        self.state.pack(side="left", padx=(10, 6))
        self.timer = ttk.Label(body, text="", style="Card.TLabel", cursor="fleur", width=8, anchor="e")
        self.timer.pack(side="left")
        self.close = ttk.Button(body, text="×", style="Tool.TButton", width=2, command=app.go_background)
        self.close.pack(side="right", padx=(6, 0))
        self.expand = ttk.Button(body, text="Mở rộng", style="Tool.TButton", command=app.leave_compact)
        self.expand.pack(side="right")
        for w in (self, body, self.handle, self.state, self.timer):
            w.bind("<ButtonPress-1>", self._press)
            w.bind("<B1-Motion>", self._drag)
            w.bind("<ButtonRelease-1>", self._release)
        self._off = (0, 0)

    def place_default(self):
        sw, sh = self.winfo_screenwidth(), self.winfo_screenheight()
        c = self.app.cfg
        x = c.compact_x if c.compact_x >= 0 else sw - self.W - self.MARGIN
        y = c.compact_y if c.compact_y >= 0 else self.MARGIN
        x = max(0, min(sw - self.W, x))  # a saved spot from a bigger screen must stay reachable
        y = max(0, min(sh - self.H, y))
        self.geometry(f"{self.W}x{self.H}+{x}+{y}")

    def show(self):
        self.place_default()
        self.deiconify()
        self.attributes("-topmost", True)
        self.lift()

    def hide(self):
        self.withdraw()

    def update_state(self, active: bool, text: str, color: str, paused: bool = False):
        self.run.configure(text="■  Dừng" if active else "▶  Bắt đầu",
                           style="CompactStop.TButton" if active else "Compact.TButton")
        if active:  # running or paused: the pause button beside stop
            self.pause.configure(text="▶" if paused else "⏸")
            self.pause.pack(side="left", padx=(4, 0), after=self.run)
        else:
            self.pause.pack_forget()
        self.state.configure(text=text, foreground=color)

    def update_timer(self, text: str, color: str):
        self.timer.configure(text=text, foreground=color)

    def _press(self, e):
        self._off = (e.x_root - self.winfo_x(), e.y_root - self.winfo_y())

    def _drag(self, e):
        self.geometry(f"+{e.x_root - self._off[0]}+{e.y_root - self._off[1]}")

    def _release(self, _e):
        if self.winfo_x() != self.app.cfg.compact_x or self.winfo_y() != self.app.cfg.compact_y:
            self.app.cfg.compact_x, self.app.cfg.compact_y = self.winfo_x(), self.winfo_y()
            self.app.changed()


def switch_image(on: bool, w: int, h: int, bg: str, ss: int = 4, enabled: bool = True):
    """The switch drawn 4x larger and scaled down: Tk's canvas ovals have no anti-aliasing,
    so drawn directly their edges look jagged."""
    from PIL import Image, ImageDraw
    col = (ACCENT if on else "#cbd5e1") if enabled else ("#bfd0f7" if on else "#e5e7eb")  # pale: unusable
    W, H = w * ss, h * ss
    im = Image.new("RGB", (W, H), bg)
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, W - 1, H - 1), radius=H // 2, fill=col)
    pad = max(2, round(h / 9)) * ss
    x = W - H + pad if on else pad
    d.ellipse((x, pad, x + H - 2 * pad - 1, H - pad - 1), fill="#ffffff")
    return im.resize((w, h), Image.LANCZOS)


class Switch(tk.Frame):
    """A toggle switch with a label; drives a tk.BooleanVar (also when the var is set from code)."""
    W, H = 34, 18  # at 96 dpi, scaled with the screen

    def __init__(self, parent, text: str, variable: tk.BooleanVar, command=None, bg: str = CARD):
        super().__init__(parent, bg=bg, cursor="hand2", takefocus=1)
        self.var, self.command, self._bg = variable, command, bg
        scale = max(1.0, self.winfo_fpixels("1i") / 96)
        self.w, self.h = round(self.W * scale), round(self.H * scale)
        self._imgs: dict = {}  # on/off -> PhotoImage, kept referenced
        self.cv = tk.Label(self, bg=bg, bd=0, highlightthickness=0)
        self.cv.pack(side="left")
        self.lbl = tk.Label(self, text=text, bg=bg, fg=TEXT, font=("Segoe UI", 10))
        self.lbl.pack(side="left", padx=(8, 0))
        for w in (self, self.cv, self.lbl):
            w.bind("<Button-1>", self._click)
        self.bind("<space>", self._click)
        variable.trace_add("write", lambda *_: self._draw())
        self._draw()

    enabled = True

    def set_enabled(self, on: bool):
        """Greyed out and not clickable while it would have no effect."""
        self.enabled = on
        self.lbl.configure(fg=TEXT if on else MUTED)
        self._draw()  # the track turns pale too: a blue "on" would look usable
        for w in (self, self.cv, self.lbl):
            w.configure(cursor="hand2" if on else "arrow")

    def _click(self, _e=None):
        if not self.enabled:
            return
        self.var.set(not self.var.get())
        if self.command:
            self.command()

    def _draw(self):
        if not self.winfo_exists():
            return
        on = bool(self.var.get())
        key = (on, self.enabled)
        if key not in self._imgs:
            from PIL import ImageTk
            self._imgs[key] = ImageTk.PhotoImage(switch_image(on, self.w, self.h, self._bg, enabled=self.enabled),
                                                 master=self)
        self.cv.configure(image=self._imgs[key])


def open_path(p: Path):
    if sys.platform == "win32":
        os.startfile(str(p))  # noqa: S606 - opening the user's own file
    else:
        subprocess.Popen(["xdg-open", str(p)])


class App:
    def __init__(self):
        load_env()
        winutil.dpi_aware()
        self.cfg = settings.load()
        self.events: queue.Queue = queue.Queue()
        self.session = session.Session(os.environ.get("SONIOX_API_KEY", ""),
                                       lambda d, k, p: self.events.put((d, k, p)))
        self.active = False
        # paused (pause_hotkey): nothing runs, as when stopped, but the transcript and the timer go on
        # after it; run_hotkey then stops for good
        self.paused = False
        self._paused_at = 0.0  # time.time() of the pause, for the transcript's note
        self._idle_voice = self._idle_target = None  # see _update_idle_voice
        self._idle_relay = self._idle_listen = None  # see _update_idle_listen
        self._idle_follow_at, self._idle_following = 0.0, False
        self.state = {"listen": "off", "speak": "off"}
        self.live = {n: soniox.Live(voice=getattr(self.cfg, n).voice, tts_speed=self._speed(n),
                                    speak_same=(n == "speak"),
                                    voice_per_speaker=n == "listen" and self.cfg.voice_per_speaker,
                                    voice_by_gender=n == "listen" and self.cfg.voice_by_gender)
                     for n in ("listen", "speak")}
        self.live["listen"].overlap = self.cfg.overlap_voices  # speak: only ever your one voice
        self.own_voice = audio.OwnVoice()  # read live by every passthrough: settings apply at once
        self._apply_own_voice()
        self._heard = {"listen": 0.0, "speak": 0.0}     # last time each direction heard sound
        self._started_at = {"listen": 0.0, "speak": 0.0}
        # meeting timer: from "Bắt đầu dịch" to "Dừng dịch"; the last duration stays shown (muted) after stopping
        self._run_started = 0.0
        self._run_elapsed = 0.0
        self._timer_text = None
        self._ttk_checked = 0.0
        self._silence_warned = {"listen": False, "speak": False}
        self._echo_warned = False  # the mic hears the meeting: said once per run
        self.speak_gate = EchoGate(self.session.echo_guard)
        self.transcript: Transcript | None = None
        self.orig = volume.OriginalVolume(backup=settings.path().parent / "volume_restore.json")
        try:
            self.orig.recover()  # a previous run that crashed may have left Teams turned down
        except OSError:
            pass
        self.router = approute.AppRouter(backup=settings.path().parent / "route_restore.json",
                                         own_exe=os.path.basename(sys.executable))
        # Nói: the meeting apps' mic onto the cable the translated voice plays into
        self.mic_router = approute.AppRouter(backup=settings.path().parent / "mic_route_restore.json",
                                             own_exe=os.path.basename(sys.executable), flow=approute.E_CAPTURE,
                                             only=proc_capture.MEETING_APPS)
        for r in (self.router, self.mic_router):
            try:
                r.recover()  # a previous run that crashed may have left Chrome playing into the cable
            except OSError:
                pass
        self._route_at, self._route_failed, self._mic_route_failed = 0.0, "", ""
        # route / restore enumerate processes and audio sessions (COM): on a worker thread, one at a time,
        # its outcome handled on the next poll()
        self._route_lock = threading.Lock()
        self._route_job: threading.Thread | None = None
        self._route_result: tuple | None = None
        self._orig_target, self._orig_applied_at, self._speak_seen = 1.0, 0.0, 0.0
        self._cable_level = 1.0  # "Qua cáp ảo": how loud audio.Relay plays the original (read on its thread)
        self._orig_pids: tuple[float, set[int]] = (0.0, set())
        self._save_job = None
        self._restart_jobs: dict[str, str] = {}
        self._restart_langs_only: dict[str, bool] = {}  # the restart waiting is only for a language change
        self._ptt_shown = False
        self._raw: dict[str, tuple] = {}  # direction -> (file, start time): raw engine event log
        self.tray = None
        self.devices = {"mic": [], "loopback": [], "out": []}

        winutil.ttk_monitor_guard.start()  # before Tk: covers ttk's helper window from its creation on
        self.root = tk.Tk()
        self.root.title(APP)
        self._set_window_icon()
        self.root.minsize(620, 700)
        self.root.geometry("660x780")
        self.root.protocol("WM_DELETE_WINDOW", self.close_window)
        self.root.bind("<Unmap>", self._on_unmap)  # the title bar's minimize button
        self._style()
        self.overlays = {
            "listen": CaptionOverlay(self.root, self.cfg.listen_overlay, "Phụ đề Nghe", self.changed),
            "speak": CaptionOverlay(self.root, self.cfg.speak_overlay, "Phụ đề Nói", self.changed),
        }
        for o in self.overlays.values():
            o.defer = True  # one redraw per poll (tick) for all the words that came, not one per word
        self._apply_overlay_flags()
        self.body = ttk.Frame(self.root)
        self.body.pack(fill="both", expand=True)
        self.compact = CompactBar(self)
        self._build()
        self.refresh_devices()
        self._place_right()

        try:
            from mt.tray import Tray
            self.tray = Tray(APP, {
                "show": lambda: self.ui(self.show_window), "compact": lambda: self.ui(self.enter_compact), "run": lambda: self.ui(self.toggle_run),
                "pause": lambda: self.ui(self.toggle_pause),
                "real_voice": lambda: self.ui(self.toggle_real_voice), "captions": lambda: self.ui(self.toggle_captions),
                "edit": lambda: self.ui(self.toggle_edit), "transcripts": lambda: self.ui(self.open_transcripts),
                "live_transcript": lambda: self.ui(self.toggle_transcript_win),
                "notes": lambda: self.ui(self.toggle_notes_win),
                "quit": lambda: self.ui(self.quit),
            }, {
                "running": lambda: self.active or self.paused, "paused": lambda: self.paused, "real_voice": lambda: self.cfg.speak.mode == "real",
                "captions": lambda: self.cfg.listen_overlay.visible or self.cfg.speak_overlay.visible,
                "edit": lambda: self.overlays["listen"].editing,
            })
        except Exception as e:  # tray is a convenience: never block the app
            print(f"[tray] {e}", file=sys.stderr)

        self.toast = Toast(self.root)
        self.transcript_win = TranscriptWindow(
            self.root, self.replay_line, opacity=self.cfg.transcript_opacity,
            geometry=self.cfg.transcript_geometry, langs=list(self.cfg.speak.quick_langs),
            on_opacity=self._transcript_opacity_changed,
            on_geometry=lambda geo: self._set_cfg("transcript_geometry", geo),
            lang_names={c: LANG_NAMES[c] for c in LANGS},
            on_hover=self.prefetch_line)
        self.notes_win = NotesWindow(
            self.root, self._load_notes(), opacity=self.cfg.notes_opacity, geometry=self.cfg.notes_geometry,
            font_size=self.cfg.notes_font, on_text=self._save_notes, on_opacity=self._notes_opacity_changed,
            on_geometry=lambda geo: self._set_cfg("notes_geometry", geo),
            on_font=lambda size: self._set_cfg("notes_font", size),
            # a line read into the meeting, as from the transcript window
            on_replay=self.replay_line, on_hover=self.prefetch_line, langs=list(self.cfg.speak.quick_langs),
            lang_names={c: LANG_NAMES[c] for c in LANGS})
        self._replays = itertools.count(1)  # replay tokens: (n, entry id, language)
        self._line_cache: dict = {}  # (entry id, language) -> a translation job (see _line_translation)
        self.usage_win = UsageWindow(self.root)
        usage.listeners.append(lambda: self.ui(self.usage_win.refresh))  # calls are counted on workers
        self.hotkeys = None
        self._free_newer_hotkeys()
        self._start_hotkeys()
        if not os.environ.get("SONIOX_API_KEY"):
            self.note("Chưa có khoá dịch vụ dịch: nhập ở tab Cài đặt.", error=True)
        if self.cfg.compact:
            self.root.after(0, self.enter_compact)
        self.root.after(50, self.poll)

    def _free_newer_hotkeys(self):
        """Settings from before the language keys, pause or the live transcript may already use a new
        default key for another hotkey: keep theirs and turn the new one off, so it never takes over a
        key they chose. Only a key still on its default is turned off."""
        defaults = settings.Settings()
        for key in NEWER_HOTKEYS:
            spec = getattr(self.cfg, key)
            if spec and spec == getattr(defaults, key) and self.hotkey_conflict(key, spec):
                setattr(self.cfg, key, "")
                settings.save(self.cfg)
                self.note(f"{spec} đã dùng cho phím khác nên phím “{HOTKEY_LABELS[key]}” đang tắt. "
                          "Chọn phím khác ở tab Cài đặt.")

    def _start_hotkeys(self):
        """(Re)register the global hotkeys."""
        if self.hotkeys:
            self.hotkeys.stop()
            self.hotkeys = None
        if not self.cfg.hotkeys:
            return
        bindings = {
            "Ctrl+Alt+V": lambda: self.ui(self.toggle_real_voice),
            "Ctrl+Alt+C": lambda: self.ui(self.toggle_captions),
            "Ctrl+Alt+Up": lambda: self.ui(self.bump_speed, 0.05),
            "Ctrl+Alt+Down": lambda: self.ui(self.bump_speed, -0.05),
        }
        for key, fn in (("run_hotkey", self.toggle_run), ("pause_hotkey", self.toggle_pause),
                        ("edit_hotkey", partial(self.toggle_edit, True))):
            if spec := getattr(self.cfg, key):  # never over a key already bound
                bindings.setdefault(spec, lambda fn=fn: self.ui(fn))
        for i, key in enumerate(LANG_HOTKEYS):
            if spec := getattr(self.cfg, key):
                bindings.setdefault(spec, lambda i=i: self.ui(self.pick_speak_lang, i))
        if spec := self.cfg.transcript_hotkey:
            bindings.setdefault(spec, lambda: self.ui(self.toggle_transcript_win))
        if spec := self.cfg.notes_hotkey:
            bindings.setdefault(spec, lambda: self.ui(self.toggle_notes_win))
        self.hotkeys = winutil.Hotkeys(bindings)
        if self.hotkeys.failed:
            self.note(f"Phím tắt đang bị app khác dùng: {', '.join(self.hotkeys.failed)}. Đổi phím ở tab "
                      "Cài đặt.")

    def hotkey_conflict(self, key: str, spec: str) -> str | None:
        """Why spec cannot be the hotkey of setting key (in the user's words), or None."""
        problem = winutil.hotkey_problem(spec)
        if problem:
            return problem
        norm = lambda s: winutil.parse_hotkey(s)  # noqa: E731
        if norm(spec) in {norm(s) for s in FIXED_HOTKEYS}:
            return f"{spec} đang dùng cho việc khác của app (xem tab Mẹo)."
        for other in HOTKEY_LABELS:
            value = getattr(self.cfg, other)
            if other != key and value and norm(value) == norm(spec):
                return f"{spec} đang dùng cho “{HOTKEY_LABELS[other]}”."
        return None

    def set_hotkey(self, key: str, spec: str):
        self._set_cfg(key, spec)
        self._start_hotkeys()
        self.redraw_state()  # the header names the start / pause keys
        for fields_ in (getattr(self, "lang_fields", {}), getattr(self, "run_fields", {})):
            if key in fields_:
                fields_[key].show()

    def show_usage(self):
        self.usage_win.show()

    # ================================================================ UI

    def _style(self):
        st = ttk.Style(self.root)
        st.theme_use("clam")  # the only built-in theme that lets us set colours
        self.root.configure(bg=BG)
        st.configure(".", font=("Segoe UI", 10), background=BG, foreground=TEXT, bordercolor=BORDER,
                     lightcolor=BG, darkcolor=BG, troughcolor="#e5e7eb", focuscolor=BG)
        st.configure("TFrame", background=BG)
        st.configure("TLabel", background=BG, foreground=TEXT)
        st.configure("Card.TFrame", background=CARD)
        st.configure("Card.TLabel", background=CARD, foreground=TEXT)
        st.configure("Title.TLabel", background=CARD, font=("Segoe UI Semibold", 11))
        st.configure("Head.TLabel", background=CARD, font=("Segoe UI Semibold", 10))
        st.configure("Hint.TLabel", background=CARD, foreground=MUTED, font=("Segoe UI", 9))
        st.configure("Dot.TLabel", background=CARD, font=("Segoe UI", 9))
        st.configure("Status.TLabel", background=BG, foreground=MUTED)
        st.configure("TButton", background=CARD, foreground=TEXT, bordercolor="#d1d5db",
                     lightcolor=CARD, darkcolor=CARD, padding=(12, 6))
        st.map("TButton", background=[("active", "#f3f4f6"), ("pressed", "#e5e7eb")])
        for name, color, hover in (("Accent", ACCENT, ACCENT_HOVER), ("Stop", DANGER, "#b91c1c")):
            st.configure(f"{name}.TButton", background=color, foreground="#ffffff", bordercolor=color,
                         lightcolor=color, darkcolor=color, font=("Segoe UI Semibold", 11), padding=(14, 8))
            st.map(f"{name}.TButton", background=[("active", hover), ("pressed", hover)],
                   foreground=[("active", "#ffffff"), ("pressed", "#ffffff")])
        for name, color, hover in (("Compact", ACCENT, ACCENT_HOVER), ("CompactStop", DANGER, "#b91c1c")):
            st.configure(f"{name}.TButton", background=color, foreground="#ffffff", bordercolor=color,
                         lightcolor=color, darkcolor=color, font=("Segoe UI Semibold", 10), padding=(12, 5))
            st.map(f"{name}.TButton", background=[("active", hover), ("pressed", hover)],
                   foreground=[("active", "#ffffff"), ("pressed", "#ffffff")])
        st.configure("Tool.TButton", padding=(7, 4))
        st.configure("TMenubutton", background=CARD, foreground=TEXT, bordercolor="#d1d5db",
                     lightcolor=CARD, darkcolor=CARD, padding=(8, 4), arrowcolor=MUTED)
        st.map("TMenubutton", background=[("active", "#f3f4f6")])
        st.configure("TCombobox", fieldbackground="#ffffff", background=CARD, arrowcolor=MUTED, padding=4,
                     bordercolor="#d1d5db", lightcolor="#ffffff", darkcolor="#ffffff")
        st.map("TCombobox", fieldbackground=[("readonly", "#ffffff")], foreground=[("readonly", TEXT)],
               selectbackground=[("readonly", "#ffffff")], selectforeground=[("readonly", TEXT)])
        self.root.option_add("*TCombobox*Listbox.font", ("Segoe UI", 10))
        self.root.option_add("*TCombobox*Listbox.selectBackground", ACCENT)
        st.configure("TEntry", fieldbackground="#ffffff", padding=4, bordercolor="#d1d5db",
                     lightcolor="#ffffff", darkcolor="#ffffff")
        st.configure("TSpinbox", fieldbackground="#ffffff", background=CARD, arrowcolor=MUTED, padding=3,
                     bordercolor="#d1d5db", lightcolor="#ffffff", darkcolor="#ffffff")
        st.configure("TNotebook", background=BG, borderwidth=0, tabmargins=(0, 0, 0, 0))
        st.configure("TNotebook.Tab", background="#e5e7eb", foreground=MUTED, padding=(13, 7), borderwidth=0,
                     font=("Segoe UI", 10), expand=(0, 0, 0, 0))
        st.map("TNotebook.Tab", background=[("selected", BG)], foreground=[("selected", ACCENT)],
               expand=[("selected", (0, 0, 0, 0)), ("!selected", (0, 0, 0, 0))],
               padding=[("selected", (13, 7)), ("!selected", (13, 7))])  # same size selected or not
        st.configure("TScrollbar", background="#d1d5db", troughcolor=BG, bordercolor=BG, arrowcolor=MUTED)

    # ---- small building blocks

    def _card(self, parent, pady=(0, 10), pad=14):
        """A white panel with a thin border; returns the frame to put widgets in."""
        outer = tk.Frame(parent, bg=CARD, highlightthickness=1, highlightbackground=BORDER, highlightcolor=BORDER)
        outer.pack(fill="x", pady=pady)
        inner = ttk.Frame(outer, style="Card.TFrame", padding=pad)
        inner.pack(fill="x")
        return inner

    def _row(self, parent, pady=(8, 0)):
        r = ttk.Frame(parent, style="Card.TFrame")
        r.pack(fill="x", pady=pady)
        return r

    def _page(self, nb, title, scroll: bool = False, fit: bool = False):
        """A tab page. scroll: a long page scrolls instead of making the window taller than the screen,
        in a view SCROLL_PAGE_H high. fit: the view asks for the whole page's height, so the page shows
        uncut wherever the screen has room and scrolls only when the window is capped by the screen."""
        f = ttk.Frame(nb, padding=12)
        nb.add(f, text=f"{title:^12}")  # padded so short names ("Họp", "Mẹo") are not narrower tabs
        if not (scroll or fit):
            return f
        f.configure(padding=(12, 12, 0, 12))
        cv = tk.Canvas(f, bg=BG, highlightthickness=0, height=SCROLL_PAGE_H)
        sb = ttk.Scrollbar(f, orient="vertical", command=cv.yview)
        inner = ttk.Frame(cv, padding=(0, 0, 10, 0))
        win = cv.create_window(0, 0, window=inner, anchor="nw")
        cv.configure(yscrollcommand=sb.set)

        def content_changed(_e=None):
            cv.configure(scrollregion=cv.bbox("all"))
            if fit and int(cv.cget("height")) != inner.winfo_reqheight():
                cv.configure(height=inner.winfo_reqheight())
        inner.bind("<Configure>", content_changed)
        cv.bind("<Configure>", lambda e: cv.itemconfigure(win, width=e.width))

        cv.configure(yscrollincrement=40)
        # One app-wide wheel handler that checks where the pointer is. Binding on <Enter>/<Leave>
        # of the page did not work: Tk sends <Leave> whenever the pointer moves onto a child widget,
        # and no <Enter> when the tab opens under a pointer that is already there.
        if not hasattr(self, "_scrollers"):
            self._scrollers = []
            self.root.bind_all("<MouseWheel>", self._wheel_scroll, add="+")
            # the wheel over a drop-down scrolls the page instead of silently changing its value
            self.root.bind_class("TCombobox", "<MouseWheel>", lambda e: self._wheel_scroll(e) or "break")
        self._scrollers.append((f, cv))
        sb.pack(side="right", fill="y")
        cv.pack(side="left", fill="both", expand=True)
        return inner

    def _wheel_scroll(self, e):
        """Scroll the page under the pointer, wherever on it the pointer is."""
        try:
            w = self.root.winfo_containing(e.x_root, e.y_root)
        except (tk.TclError, KeyError):  # pointer over a popup (combobox list) or another app
            w = None
        if w is None:
            w = getattr(e, "widget", None)  # Tk delivered the event to it
            if isinstance(w, str):  # bind_all may pass a path name
                try:
                    w = self.root.nametowidget(w)
                except (tk.TclError, KeyError):
                    return
        while w is not None:
            for page, cv in self._scrollers:
                if w is page:
                    if cv.winfo_ismapped():
                        steps = -int(e.delta / 120) or (-1 if e.delta > 0 else 1)
                        cv.yview_scroll(steps, "units")
                    return
            w = w.master

    def _title(self, parent, text, sub=""):
        ttk.Label(parent, text=text, style="Title.TLabel").pack(anchor="w")
        if sub:
            ttk.Label(parent, text=sub, style="Hint.TLabel", wraplength=560, justify="left").pack(anchor="w")

    def _switch(self, parent, text, var, command):
        return Switch(parent, text, var, command)

    def _doc_view(self, parent, text: str):
        """Read-only, scrollable text in a card; lines in capitals are section headings."""
        card = tk.Frame(parent, bg=CARD, highlightthickness=1, highlightbackground=BORDER)
        sb = ttk.Scrollbar(card, orient="vertical")
        txt = tk.Text(card, wrap="word", font=("Segoe UI", 10), relief="flat", padx=14, pady=10, bg=CARD,
                      fg=TEXT, highlightthickness=0, yscrollcommand=sb.set, spacing3=2)
        sb.configure(command=txt.yview)
        txt.insert("1.0", text)
        for m in re.finditer(r"^[A-ZÀ-Ỹ][A-ZÀ-Ỹ ()]+$", text, re.M):  # section headings
            txt.tag_add("h", f"1.0+{m.start()}c", f"1.0+{m.end()}c")
        txt.tag_configure("h", font=("Segoe UI Semibold", 10), foreground=ACCENT, spacing1=8)
        txt.configure(state="disabled")
        sb.pack(side="right", fill="y")
        txt.pack(side="left", fill="both", expand=True)
        return card

    def show_deepseek_guide(self):
        """How to get a DeepSeek key and use it here, in its own window (open beside Settings)."""
        win = getattr(self, "_guide_win", None)
        if win is not None and win.winfo_exists():
            win.deiconify()
            win.lift()
            win.focus_force()
            return
        self._guide_win = win = tk.Toplevel(self.root)
        win.title(f"Hướng dẫn cài DeepSeek · {APP}")
        win.configure(bg=BG)
        win.transient(self.root)
        win.geometry(f"640x560+{self.root.winfo_rootx() + 40}+{self.root.winfo_rooty() + 40}")
        win.minsize(420, 300)
        bar = ttk.Frame(win, padding=(12, 0, 12, 12))
        bar.pack(side="bottom", fill="x")
        ttk.Button(bar, text="Mở trang DeepSeek", style="Accent.TButton",
                   command=lambda: webbrowser.open(DEEPSEEK_URL)).pack(side="left")
        ttk.Button(bar, text="Đóng", command=win.destroy).pack(side="right")
        self._doc_view(win, DEEPSEEK_GUIDE).pack(fill="both", expand=True, padx=12, pady=12)
        win.bind("<Escape>", lambda _e: win.destroy())

    def _build(self):
        for w in self.body.winfo_children():
            w.destroy()
        head = tk.Frame(self.body, bg=CARD, highlightthickness=1, highlightbackground=BORDER)
        head.pack(fill="x")
        hin = ttk.Frame(head, style="Card.TFrame", padding=(14, 12))
        hin.pack(fill="x")
        self.run_btn = ttk.Button(hin, text="▶  Bắt đầu dịch", style="Accent.TButton", command=self.toggle_run)
        self.run_btn.pack(side="left")
        self.pause_btn = ttk.Button(hin, text="⏸  Tạm dừng", style="Tool.TButton", command=self.toggle_pause)
        info = ttk.Frame(hin, style="Card.TFrame")
        info.pack(side="left", padx=10)
        self.state_lbl = ttk.Label(info, text="", style="Title.TLabel")
        self.state_lbl.pack(anchor="w")
        self.state_sub = ttk.Label(info, text="", style="Hint.TLabel")
        self.state_sub.pack(anchor="w")
        self.timer_lbl = ttk.Label(hin, text="", style="Card.TLabel", font=("Segoe UI", 15))
        self.timer_lbl.pack(side="right")
        self._timer_text = None  # rebuilt window: show the time again


        # second row: meeting profile (the combobox takes the free width)
        prow = ttk.Frame(head, style="Card.TFrame", padding=(14, 0, 14, 12))
        prow.pack(fill="x")
        ttk.Label(prow, text="Hồ sơ", style="Hint.TLabel").pack(side="left", padx=(0, 8))
        self.v_profile = tk.StringVar(value=self.cfg.current_profile or NO_PROFILE)
        self.profile_box = ttk.Combobox(prow, textvariable=self.v_profile, state="readonly",
                                        values=[NO_PROFILE] + sorted(self.cfg.profiles))
        self.profile_box.pack(side="left", fill="x", expand=True)
        self.profile_box.bind("<<ComboboxSelected>>", lambda _e: self.switch_profile(self.v_profile.get()))
        menu = tk.Menu(self.root, tearoff=0)
        menu.add_command(label="Lưu hồ sơ hiện tại", command=self.save_profile)
        menu.add_command(label="Lưu thành hồ sơ mới…", command=self.save_profile_as)
        menu.add_separator()
        menu.add_command(label="Xoá hồ sơ", command=self.delete_profile)
        more = ttk.Button(prow, text="⋯", style="Tool.TButton", width=3)
        more.configure(command=lambda: menu.tk_popup(more.winfo_rootx(), more.winfo_rooty() + more.winfo_height()))
        more.pack(side="left", padx=(6, 0))

        self.status = ttk.Label(self.body, text="", style="Status.TLabel", wraplength=600, padding=(14, 4, 14, 8))
        self.status.pack(side="bottom", fill="x")
        self.nb = nb = ttk.Notebook(self.body)
        nb.pack(fill="both", expand=True, padx=8, pady=(10, 0))
        self._tab_meeting(nb)
        self._tab_captions(nb)
        self._tab_devices(nb)
        self._tab_voice(nb)
        self._tab_transcripts(nb)
        self._tab_settings(nb)
        tips = self._page(nb, "Mẹo")
        self._doc_view(tips, TIPS).pack(fill="both", expand=True)
        self.redraw_state()
        self.refresh_deps()
        self.root.after_idle(self._fit_window)

    # ---- Họp tab: everything used during a meeting

    def _lang_combo(self, parent, name: str, key: str, values: list[str]):
        d = getattr(self.cfg, name)
        var = tk.StringVar(value=lang_label(getattr(d, key)))
        cb = ttk.Combobox(parent, textvariable=var, values=[lang_label(c) for c in values],
                          state="readonly", width=17)
        cb.bind("<<ComboboxSelected>>", lambda _e: self.set_dir(name, key, lang_code(var.get())))
        return cb, var

    def _direction_card(self, parent, name: str, title: str, sub: str):
        d = getattr(self.cfg, name)
        card = self._card(parent)
        head = ttk.Frame(card, style="Card.TFrame")
        head.pack(fill="x")
        v_on = tk.BooleanVar(value=d.enabled)
        self._switch(head, "Bật", v_on, lambda: self.set_dir(name, "enabled", v_on.get())).pack(side="right")
        dot = ttk.Label(head, text="", style="Dot.TLabel", width=22, anchor="e")
        dot.pack(side="right", padx=(0, 10))
        meter = tk.Canvas(head, width=70, height=10, highlightthickness=0, bg="#e5e7eb")
        meter.pack(side="right", padx=(0, 8))
        meter.create_rectangle(0, 0, 0, 10, width=0, fill=SUCCESS, tags="bar")
        setattr(self, f"meter_{name}", meter)
        t = ttk.Frame(head, style="Card.TFrame")
        t.pack(side="left")
        self._title(t, title, sub)

        # (where the listen direction hears the meeting from, "Nghe từ", is on the Thiết bị tab)
        row = lang_row = self._row(card, (12, 0))
        ttk.Label(row, text="Dịch từ", style="Card.TLabel").pack(side="left")
        cb_src, v_src = self._lang_combo(row, name, "src", SRC_LANGS)
        cb_src.pack(side="left", padx=(8, 4))
        cb_dst, v_dst = self._lang_combo(row, name, "dst", LANGS)
        if name == "speak":
            self.v_speak_dst = v_dst  # the language keys change it too
        swap_btn = None

        def swap():
            s, t_ = d.src, d.dst
            if s == "auto":  # nothing to swap with: speak the target language, translate into English (or Vietnamese)
                s, t_ = t_, ("en" if t_ != "en" else "vi")
                new_src, new_dst = s, t_
            else:
                new_src, new_dst = t_, s
            v_src.set(lang_label(new_src))
            v_dst.set(lang_label(new_dst))
            self.set_dir(name, "src", new_src)
            self.set_dir(name, "dst", new_dst)
        swap_btn = ttk.Button(row, text="↔", style="Tool.TButton", width=3, command=swap)
        swap_btn.pack(side="left")
        cb_dst.pack(side="left", padx=(4, 0))
        hint = None
        if name == "listen":
            hint = ttk.Label(card, text="", style="Hint.TLabel")
            hint.pack(anchor="w", pady=(4, 0))

        alt_row = None
        if name == "speak":
            # one key per language: pressed in the meeting, your words are translated into it from then on
            alt_row = ttk.Frame(card, style="Card.TFrame")
            ttk.Label(alt_row, text="Phím đổi ngôn ngữ", style="Card.TLabel").pack(anchor="w")
            slots = ttk.Frame(alt_row, style="Card.TFrame")
            slots.pack(fill="x", pady=(4, 0))
            lang_msg = ttk.Label(alt_row, text="Khi họp bấm phím là giọng dịch đổi ngay. Bấm vào nút phím để "
                                 "gán phím khác.", style="Hint.TLabel", wraplength=600, justify="left")
            none = "(không dùng)"
            self.lang_fields, self.v_quick_langs = {}, []
            for i, key in enumerate(LANG_HOTKEYS):
                cell = ttk.Frame(slots, style="Card.TFrame")
                cell.pack(side="left", padx=(0, 8))
                self.lang_fields[key] = HotkeyField(cell, self, key, msg=lang_msg, width=10)
                self.lang_fields[key].pack(side="left")
                code = d.quick_langs[i]
                var = tk.StringVar(value=LANG_NAMES.get(code, code) if code else none)
                box = ttk.Combobox(cell, textvariable=var, state="readonly", width=11,  # names only: 3 fit a row
                                   values=[none] + [LANG_NAMES[c] for c in LANGS])
                box.pack(side="left", padx=(4, 0))
                box.bind("<<ComboboxSelected>>", lambda _e, i=i, var=var: self.set_quick_lang(
                    i, next((c for c in LANGS if LANG_NAMES[c] == var.get()), "")))
                self.v_quick_langs.append(var)
            lang_msg.pack(anchor="w", pady=(4, 0))

        row = sw_row = self._row(card, (10, 0))
        v_cap, v_voice = tk.BooleanVar(value=d.captions), tk.BooleanVar(value=d.voice)
        v_tr = tk.BooleanVar(value=d.translate)

        sw_tr = sw_cap = sw_voice = None
        shown = {}

        def refresh():
            """What can be changed now. The direction switched off: nothing of its card (the "Bật" switch
            apart). "Dịch" off (Nghe): no target language, no swap, no "Giọng dịch" (the voice reads the
            translation, there is none). Idempotent and cheap: redraw_state calls it on every state change."""
            on = bool(d.enabled)
            tr = bool(d.translate) if name == "listen" else True
            state = (on, tr)
            if shown.get("state") == state:
                return
            shown["state"] = state
            for sw, ok in ((sw_tr, on), (sw_cap, on), (sw_voice, on and tr)):
                if sw is not None:
                    sw.set_enabled(ok)
            cb_src.configure(state="readonly" if on else "disabled")
            cb_dst.configure(state="readonly" if on and tr else "disabled")
            swap_btn.configure(state="normal" if on and tr else "disabled")
            if name == "listen":
                box = getattr(self, "source_box", None)  # on the Thiết bị tab
                if box is not None and box.winfo_exists():
                    box.configure(state="readonly" if on else "disabled")
                hint.configure(text="“Tự nhận biết”: ai nói sẵn ngôn ngữ đích thì hiện nguyên văn." if tr else
                               "Không dịch: chỉ nhận dạng và hiện phụ đề gốc (không gửi yêu cầu dịch), "
                               "nên cũng không có Giọng dịch.")
            else:
                for box in (getattr(self, "mode_box", None), getattr(self, "key_box", None)):
                    if box is not None:
                        box.configure(state="readonly" if on else "disabled")
        self._dir_ui = getattr(self, "_dir_ui", {})
        self._dir_ui[name] = refresh

        def show_translate():
            refresh()
        if name == "listen":
            sw_tr = self._switch(row, "Dịch", v_tr, lambda: (
                self.set_dir(name, "translate", v_tr.get()), show_translate()))
            sw_tr.pack(side="left", padx=(0, 24))
        sw_cap = self._switch(row, "Phụ đề", v_cap, lambda: self.set_dir(name, "captions", v_cap.get()))
        sw_cap.pack(side="left")
        if name == "listen":  # speak: the translation is always spoken, "Giọng thật" is the no-voice mode
            sw_voice = self._switch(row, "Giọng dịch", v_voice, lambda: self.set_dir(name, "voice", v_voice.get()))
            sw_voice.pack(side="left", padx=(24, 0))
        if name == "listen":
            refresh()

        # this direction's translated voice: how fast it is read (each direction its own) and, for Nghe,
        # how the meeting's own voice gives way to it
        audio_box = ttk.Frame(card, style="Card.TFrame")
        audio_box.pack(fill="x", after=sw_row)
        if not isinstance(getattr(self, "v_speed", None), dict):
            self.v_speed = {}
        self.v_speed[name] = tk.DoubleVar(value=self._speed(name))
        self._slider(audio_box, "Tốc độ đọc", self.v_speed[name], 0.7, 1.3, lambda v: self.set_speed(name, v))
        if name == "listen":
            self.v_orig = tk.DoubleVar(value=self.cfg.original_volume)
            self._slider(audio_box, "Giọng gốc", self.v_orig, 0.1, 1.0, self.set_original_volume, pct=True)
            self.v_duck = tk.BooleanVar(value=self.cfg.duck_only)
            self._switch(self._row(audio_box, (4, 0)), "Chỉ giảm giọng gốc khi đang đọc giọng dịch", self.v_duck,
                         lambda: self._set_cfg("duck_only", self.v_duck.get())).pack(side="left", padx=(INDENT, 0))
            self.v_overlap = tk.BooleanVar(value=self.cfg.overlap_voices)
            self.sw_overlap = self._switch(self._row(audio_box, (4, 0)),
                                           "Cho phép 2 giọng dịch cùng lúc khi đổi người nói (tai nghe: trái / phải)",
                                           self.v_overlap, self.set_overlap_voices)
            self.sw_overlap.pack(side="left", padx=(INDENT, 0))
        if name == "speak":
            # the three ways to talk in the meeting, first in the card: the rest depends on it
            mode_row = ttk.Frame(card, style="Card.TFrame")
            mode_row.pack(fill="x", pady=(12, 0), before=lang_row)
            ttk.Label(mode_row, text="Chế độ", style="Card.TLabel").pack(side="left")
            self.v_mode = tk.StringVar(value=SPEAK_MODE_LABELS[d.mode])
            cb = ttk.Combobox(mode_row, textvariable=self.v_mode, state="readonly",
                              values=[SPEAK_MODE_LABELS[m] for m in settings.SPEAK_MODES])
            cb.pack(side="left", fill="x", expand=True, padx=(8, 0))
            keys = list(winutil.PTT_KEYS)
            key_labels = [winutil.PTT_KEYS[k][0] for k in keys]
            self.v_key = tk.StringVar(value=winutil.PTT_KEYS.get(d.ptt_key, winutil.PTT_KEYS["RCTRL"])[0])
            key_box = ttk.Combobox(mode_row, textvariable=self.v_key, state="readonly", width=18, values=key_labels)
            mode_hint = ttk.Label(card, text="", style="Hint.TLabel", wraplength=600, justify="left")
            mode_hint.pack(anchor="w", pady=(4, 0), after=mode_row)

            def show_mode():
                mode = d.mode
                if mode == "key":
                    key_box.pack(side="left", padx=(8, 0))
                else:
                    key_box.pack_forget()
                if mode == "real":  # nothing is translated: languages and voice do not apply
                    lang_row.pack_forget()
                    alt_row.pack_forget()
                    sw_row.pack_forget()
                    audio_box.pack_forget()
                else:
                    lang_row.pack(fill="x", pady=(10, 0), after=mode_hint)
                    alt_row.pack(fill="x", pady=(10, 0), after=lang_row)
                    sw_row.pack(fill="x", pady=(10, 0), after=alt_row)
                    audio_box.pack(fill="x", after=sw_row)
                key = winutil.PTT_KEYS.get(d.ptt_key, winutil.PTT_KEYS["RCTRL"])[0]
                mode_hint.configure(text={
                    "real": "Cuộc họp nghe giọng thật của bạn. Không dùng dịch vụ dịch, không tính phí.",
                    "key": f"Giữ {key}: cuộc họp nghe giọng dịch. Thả phím: giọng thật. "
                           "Chỉ tính phí khi giữ phím.",
                    "always": "Mọi lời bạn nói đều được dịch. Kết nối dịch vụ dịch suốt lúc chạy.",
                }[mode])
                if getattr(self, "status", None) is not None:  # built: fit the window to the card
                    self.root.after_idle(self._fit_window)

            def pick_mode(_e=None):
                mode = next(m for m, label in SPEAK_MODE_LABELS.items() if label == self.v_mode.get())
                self.set_dir(name, "mode", mode)
                show_mode()

            def pick_key(_e=None):
                self.set_dir(name, "ptt_key", keys[key_labels.index(self.v_key.get())])
                show_mode()
            cb.bind("<<ComboboxSelected>>", pick_mode)
            key_box.bind("<<ComboboxSelected>>", pick_key)
            self.mode_box, self.key_box, self.mode_hint = cb, key_box, mode_hint
            self._show_mode = show_mode
            show_mode()
            refresh()
        setattr(self, f"vars_{name}", {"enabled": v_on, "captions": v_cap,
                                       **({"voice": v_voice} if name == "listen" else {})})
        setattr(self, f"dot_{name}", dot)

    def _tab_meeting(self, nb):
        f = self._page(nb, "Họp", fit=True)
        self._direction_card(f, "listen", "🎧  Nghe", "Người khác nói → phụ đề / giọng dịch cho bạn")
        self._direction_card(f, "speak", "🎤  Nói", "Bạn nói → giọng dịch phát vào cuộc họp")

        row = ttk.Frame(f)
        row.pack(fill="x", pady=(2, 0))
        self.edit_btn = ttk.Button(row, text="Chỉnh vị trí phụ đề", command=self.toggle_edit)
        self.edit_btn.pack(side="left")
        ttk.Button(row, text="Transcript trực tiếp", command=self.toggle_transcript_win).pack(side="left", padx=6)
        ttk.Button(row, text="Ghi chú", command=self.toggle_notes_win).pack(side="left")
        self.v_save_tr = tk.BooleanVar(value=self.cfg.save_transcript)
        sw = Switch(row, "Lưu biên bản khi dịch", self.v_save_tr,
                    lambda: self._set_cfg("save_transcript", self.v_save_tr.get()), bg=BG)
        sw.pack(side="right")

    def _slider(self, parent, label, var, lo, hi, on_change, hint="", pct: bool = False):
        row = ttk.Frame(parent, style="Card.TFrame")
        row.pack(fill="x", pady=(8, 0))
        ttk.Label(row, text=label, style="Card.TLabel", width=14).pack(side="left")
        self._slider_body(row, var, lo, hi, on_change, pct)
        if hint:
            ttk.Label(parent, text=hint, style="Hint.TLabel", wraplength=560, justify="left"
                      ).pack(anchor="w", padx=(INDENT, 0))

    def _slider_body(self, row, var, lo, hi, on_change, pct: bool = False):
        """The slider and its value label, packed into an existing row."""
        val = ttk.Label(row, width=6, anchor="e", style="Card.TLabel")
        val.pack(side="right")
        fmt = (lambda v: f"{v * 100:.0f}%") if pct else (lambda v: f"{v:.2f}×")

        def moved(_=None):
            v = round(var.get() / 0.05) * 0.05
            val.configure(text=fmt(v))
            on_change(v)
        Slider(row, var, lo, hi, moved).pack(side="left", fill="x", expand=True, padx=6)
        val.configure(text=fmt(var.get()))
        var.trace_add("write", lambda *_: val.winfo_exists() and val.configure(text=fmt(var.get())))

    # ---- Phụ đề tab

    def _sync_layout_ui(self, name: str):
        """Only the setting of the chosen layout can be changed: sentences kept, or rows."""
        lines = getattr(self.cfg, f"{name}_overlay").layout in ("lines", "paragraph")  # both: rows
        for key, sb in getattr(self, "_layout_spins", {}).get(name, {}).items():
            try:
                sb.configure(state="normal" if (key == "rows") == lines else "disabled")
            except tk.TclError:
                pass  # the settings window was rebuilt

    def _tab_captions(self, nb):
        f = self._page(nb, "Phụ đề", fit=True)
        self._layout_spins: dict[str, dict] = {}
        self._cap_deps: dict[str, dict] = {}  # per caption box: the switches / spinbox refresh_deps greys out
        keys = list(PRESETS)
        for name, title, sub in (("listen", "Phụ đề Nghe", "Lời người khác nói"),
                                 ("speak", "Phụ đề Nói", "Để bạn kiểm tra bản dịch của mình")):
            o = getattr(self.cfg, f"{name}_overlay")
            c = self._card(f)
            self._title(c, title, sub)
            r1 = self._row(c, (10, 0))
            ttk.Label(r1, text="Vị trí", style="Card.TLabel", width=14).pack(side="left")
            v_pre = tk.StringVar(value=PRESETS.get(o.preset, PRESETS["bottom"]))
            cb = ttk.Combobox(r1, textvariable=v_pre, values=[PRESETS[k] for k in keys], state="readonly", width=34)
            cb.pack(side="left")
            cb.bind("<<ComboboxSelected>>", lambda _e, n=name, v=v_pre:
                    self.set_overlay(n, "preset", keys[[PRESETS[x] for x in keys].index(v.get())]))
            r2 = self._row(c)
            ttk.Label(r2, text="Cỡ chữ", style="Card.TLabel", width=14).pack(side="left")
            for label, key, lo, hi in (("", "font_size", 10, 48), ("Giữ câu trước", "history", 0, settings.HISTORY_MAX)):
                if label:
                    ttk.Label(r2, text=label, style="Card.TLabel").pack(side="left", padx=(18, 0))
                var = tk.IntVar(value=getattr(o, key))
                sb = ttk.Spinbox(r2, from_=lo, to=hi, textvariable=var, width=4,
                                 command=lambda n=name, k=key, v=var: self.set_overlay(n, k, int(v.get())))
                sb.pack(side="left", padx=(6, 0))
                for ev in ("<FocusOut>", "<Return>"):
                    sb.bind(ev, lambda _e, n=name, k=key, v=var, a=lo, b=hi: self._spin(n, k, v, a, b))
                if key == "history":
                    self._layout_spins.setdefault(name, {})["history"] = sb
            ttk.Label(r2, text="câu, cộng câu đang nói", style="Hint.TLabel").pack(side="left", padx=(6, 0))
            rl = self._row(c)
            ttk.Label(rl, text="Hiển thị", style="Card.TLabel", width=14).pack(side="left")
            layouts = {"lines": "Theo dòng (chữ mới luôn ở dòng dưới cùng)", "sentences": "Theo câu (giữ cả câu)",
                       "paragraph": "Đoạn liền (như Transcript, chữ hiện ngay)"}
            v_lay = tk.StringVar(value=layouts.get(o.layout, layouts["lines"]))
            cl = ttk.Combobox(rl, textvariable=v_lay, values=list(layouts.values()), state="readonly", width=38)
            cl.pack(side="left")
            cl.bind("<<ComboboxSelected>>", lambda _e, n=name, v=v_lay, m=layouts:
                    self.set_overlay(n, "layout", next(k for k, x in m.items() if x == v.get())))
            ttk.Label(rl, text="Số dòng", style="Card.TLabel").pack(side="left", padx=(18, 0))
            v_rows = tk.IntVar(value=o.rows)
            sb = ttk.Spinbox(rl, from_=1, to=settings.ROWS_MAX, textvariable=v_rows, width=4,
                             command=lambda n=name, v=v_rows: self.set_overlay(n, "rows", int(v.get())))
            sb.pack(side="left", padx=(6, 0))
            for ev in ("<FocusOut>", "<Return>"):
                sb.bind(ev, lambda _e, n=name, v=v_rows: self._spin(n, "rows", v, 1, settings.ROWS_MAX))
            setattr(self, f"v_rows_{name}", v_rows)  # dragging the box changes the rows: shown here too
            self._layout_spins.setdefault(name, {})["rows"] = sb
            self._sync_layout_ui(name)
            rb = self._row(c)
            v_src = tk.BooleanVar(value=o.show_source)
            deps = self._cap_deps.setdefault(name, {"sw": [], "scale": None})
            sw = self._switch(rb, "Song ngữ (câu gốc nhỏ phía trên)", v_src,
                              lambda n=name, v=v_src: self.set_bilingual(n, v.get()))
            sw.pack(side="left")
            deps["sw"].append(sw)
            ttk.Label(rb, text="Cỡ câu gốc", style="Card.TLabel").pack(side="left", padx=(18, 0))
            v_sc = tk.IntVar(value=round(o.source_scale * 100))

            def set_scale(_e=None, n=name, v=v_sc):
                try:
                    pct = max(40, min(100, int(v.get())))
                except (ValueError, tk.TclError):
                    pct = round(getattr(self.cfg, f"{n}_overlay").source_scale * 100)
                v.set(pct)
                self.set_overlay(n, "source_scale", pct / 100)
            sb = ttk.Spinbox(rb, from_=40, to=100, increment=10, textvariable=v_sc, width=4, command=set_scale)
            sb.pack(side="left", padx=(6, 2))
            deps["scale"] = sb
            sb.bind("<FocusOut>", set_scale)
            sb.bind("<Return>", set_scale)
            ttk.Label(rb, text="%", style="Card.TLabel").pack(side="left")
            if name == "listen":  # only the meeting has several speakers
                v_spk = tk.BooleanVar(value=o.show_speaker)
                sw = self._switch(self._row(c), "Hiện người nói (Người 1, Nam 2, Nữ 3…)", v_spk,
                                  lambda n=name, v=v_spk: self.set_overlay(n, "show_speaker", v.get()))
                sw.pack(side="left")
                deps["sw"].append(sw)
            rt = self._row(c)
            v_tw = tk.BooleanVar(value=o.typewriter)
            sw = self._switch(rt, "Hiện lần lượt từng chữ (như YouTube)", v_tw,
                              lambda n=name, v=v_tw: self.set_overlay(n, "typewriter", v.get()))
            sw.pack(side="left")
            deps["sw"].append(sw)
            v_op = tk.DoubleVar(value=o.opacity)
            self.v_cap_opacity = getattr(self, "v_cap_opacity", {})
            self.v_cap_opacity[name] = v_op  # kept in step when Ctrl + wheel changes it on the caption box
            self._slider(c, "Độ đậm nền", v_op, 0.3, 1.0,
                         lambda v, n=name: self.set_overlay(n, "opacity", round(v, 2)), pct=True)
        c = self._card(f)
        r = self._row(c, (0, 0))
        ttk.Label(r, text="Tự ẩn phụ đề sau", style="Card.TLabel").pack(side="left")
        self.v_hide = tk.IntVar(value=int(self.cfg.hide_after_s))
        sb = ttk.Spinbox(r, from_=0, to=60, textvariable=self.v_hide, width=4, command=self.set_hide)
        sb.pack(side="left", padx=6)
        sb.bind("<FocusOut>", lambda _e: self.set_hide())
        ttk.Label(r, text="giây im lặng (0 = luôn hiện)", style="Card.TLabel").pack(side="left")

    # ---- Thiết bị tab

    def _tab_devices(self, nb):
        f = self._page(nb, "Thiết bị", fit=True)
        self.dev_boxes = {}
        # one volume per row; the translated-voice ones are the same as on the Giọng dịch tab (shared vars)
        self.v_in_listen = tk.DoubleVar(value=self.cfg.listen.input_volume)
        self.v_in_speak = tk.DoubleVar(value=self.cfg.speak.input_volume)
        self.v_vol_listen = tk.DoubleVar(value=self.cfg.listen.voice_volume)
        self.v_vol_speak = tk.DoubleVar(value=self.cfg.speak.voice_volume)
        for name, title, rows, hint in (
            ("listen", "🎧  Chiều Nghe",
             (("source", None, "Nghe từ", "Âm lượng thu",
               self.v_in_listen, 0.2, lambda v: self.set_input_volume("listen", v)),
              ("voice_out", "out", "Phát giọng dịch ra", "Âm lượng phát",
               self.v_vol_listen, 0.0, lambda v: self.set_voice_volume("listen", v))),
             "Âm lượng thu: độ to tiếng cuộc họp mà app nghe để nhận dạng, không đổi tiếng bạn nghe. Tăng lên "
             "nếu người nói nhỏ bị bỏ sót. Nghe qua cáp ảo: tiếng cuộc họp cũng phát ra nơi phát giọng dịch."),
            ("speak", "🎤  Chiều Nói",
             (("device", "mic", "Micro của bạn", "Âm lượng thu",
               self.v_in_speak, 0.2, lambda v: self.set_input_volume("speak", v)),
              ("voice_out", "out", "Phát giọng dịch vào\n(mic ảo, vd CABLE Input)", "Âm lượng phát",
               self.v_vol_speak, 0.0, lambda v: self.set_voice_volume("speak", v))),
             "Âm lượng thu: độ to micro khi app nhận dạng giọng bạn. Giọng thật đi thẳng vào họp "
             "chỉnh ở tab Giọng dịch."),
        ):
            c = self._card(f)
            self._title(c, title)
            grid = ttk.Frame(c, style="Card.TFrame")
            grid.pack(fill="x", pady=(6, 0))
            grid.columnconfigure(1, weight=1)
            for i, (key, kind, label, vol_label, vol_var, vol_lo, vol_set) in enumerate(rows):
                ttk.Label(grid, text=label, style="Card.TLabel", justify="left").grid(
                    row=2 * i, column=0, sticky="w", pady=(4, 0), padx=(0, 14))
                if key == "source":  # what the listen direction hears: whole PC, one app, a cable
                    self.v_source = var = tk.StringVar()
                    self.source_box = cb = ttk.Combobox(grid, textvariable=var, state="readonly",
                                                        postcommand=self.refresh_sources)  # apps re-scanned
                    cb.grid(row=2 * i, column=1, sticky="ew", pady=(4, 0))
                    cb.bind("<<ComboboxSelected>>", lambda _e: self.set_source(self.v_source.get()))
                    if not self.cfg.listen.enabled:
                        cb.configure(state="disabled")
                else:
                    var = tk.StringVar()
                    cb = ttk.Combobox(grid, textvariable=var, state="readonly")
                    cb.grid(row=2 * i, column=1, sticky="ew", pady=(4, 0))
                    cb.bind("<<ComboboxSelected>>", lambda _e, n=name, k=key, v=var: self.set_device(n, k, v.get()))
                    self.dev_boxes[(name, key)] = (cb, var, kind)
                vr = ttk.Frame(grid, style="Card.TFrame")
                vr.grid(row=2 * i + 1, column=1, sticky="ew", pady=(2, 6))
                ttk.Label(vr, text=vol_label, style="Hint.TLabel", width=13).pack(side="left")
                self._slider_body(vr, vol_var, vol_lo, 2.0, vol_set, pct=True)
            if name == "listen":  # with a cable: how the meeting app must be set, and the auto switch
                self.source_hint = ttk.Label(c, text="", style="Hint.TLabel", wraplength=560, justify="left")
                self.v_cable_auto = tk.BooleanVar(value=self.cfg.cable_auto)
                self.cable_auto_row = ttk.Frame(c, style="Card.TFrame")
                self._switch(self.cable_auto_row, "Tự chuyển âm thanh các ứng dụng vào cáp khi dịch (trả lại khi "
                             "dừng)", self.v_cable_auto,
                             lambda: self.set_cable_auto(self.v_cable_auto.get())).pack(side="left")
            ttk.Label(c, text=hint, style="Hint.TLabel", wraplength=560, justify="left").pack(anchor="w", pady=(2, 0))
            if name == "speak" and approute.supported():
                self.v_mic_auto = tk.BooleanVar(value=self.cfg.mic_auto)
                self._switch(self._row(c, (8, 0)), "Tự chuyển micro của Teams, Zoom, trình duyệt sang cáp ảo khi "
                             "dịch (trả lại khi dừng)", self.v_mic_auto,
                             lambda: self.set_mic_auto(self.v_mic_auto.get())).pack(side="left")
                ttk.Label(c, text="Khi phát giọng dịch vào cáp ảo (vd CABLE Input), ứng dụng họp nhận micro là đầu "
                                  "kia của cáp (CABLE Output). Ứng dụng đã chọn micro riêng trong cài đặt của nó "
                                  "phải chọn “Mặc định” hoặc “CABLE Output” (Teams mới không có “Mặc định”: chọn "
                                  "hẳn “CABLE Output”); cuộc gọi đang diễn ra có thể cần tắt rồi bật lại micro.",
                          style="Hint.TLabel", wraplength=560, justify="left").pack(anchor="w", pady=(2, 0))
        ttk.Button(f, text="Làm mới danh sách thiết bị", command=self.refresh_devices).pack(anchor="w")

    # ---- Giọng dịch tab: voice, fine volume, glossary

    def _tab_voice(self, nb):
        f = self._page(nb, "Giọng dịch", scroll=True)
        c = self._card(f)
        self._title(c, "Giọng đọc", "Tên giọng Soniox (Adrian, Maya…) hoặc ID của giọng bạn đã clone. "
                                    "Nhấn Enter để áp dụng.")
        self.v_voice_name = tk.StringVar(value=self.cfg.voice_name)
        self.v_speak_voice_name = tk.StringVar(value=self.cfg.speak_voice_name)
        self.v_per_speaker = tk.BooleanVar(value=self.cfg.voice_per_speaker)
        self.v_by_gender = tk.BooleanVar(value=self.cfg.voice_by_gender)

        def hint(text):
            ttk.Label(c, text=text, style="Hint.TLabel", wraplength=560 - INDENT,
                      justify="left").pack(anchor="w", padx=(INDENT, 0), pady=(2, 0))

        for name, label, var in (("listen", "Giọng dịch", self.v_voice_name),
                                 ("speak", "Giọng nói", self.v_speak_voice_name)):
            row = self._row(c)
            ttk.Label(row, text=label, style="Card.TLabel", width=13).pack(side="left")
            e = ttk.Entry(row, textvariable=var, width=40)
            e.pack(side="left")
            e.bind("<FocusOut>", lambda _e, n=name: self.set_voice_name(n))
            e.bind("<Return>", lambda _e, n=name: self.set_voice_name(n))
            if name == "listen":
                hint("Đọc bản dịch cuộc họp cho bạn nghe (chiều Nghe). Với Mỗi người một giọng, nhập nhiều "
                     "giọng cách nhau bằng dấu phẩy, theo thứ tự người nói: Daniel, Maya, Owen")
                self.sw_per_speaker = self._switch(self._row(c, (4, 0)), "Mỗi người một giọng", self.v_per_speaker,
                                                   self.set_voice_per_speaker)
                self.sw_per_speaker.pack(side="left", padx=(INDENT, 0))
                hint("Người nói thứ 1, 2… lần lượt dùng các giọng ở trên; hết danh sách thì dùng thêm "
                     "Maya, Daniel, Nina, Owen… Máy có thể nhầm người khi hai người nói chen nhau.")
                self.sw_by_gender = self._switch(self._row(c, (4, 0)), "Tự chọn giọng nam/nữ theo người nói",
                                                 self.v_by_gender, self.set_voice_by_gender)
                self.sw_by_gender.pack(side="left", padx=(INDENT, 0))
                hint("Đo cao độ giọng: giọng trầm đọc bằng giọng nam, giọng cao bằng giọng nữ (ưu tiên các giọng "
                     "ở trên cùng loại). Mỗi câu được xét theo chính giọng gốc của câu đó khi đủ rõ, nên vẫn đúng "
                     "khi máy gộp hai người làm một. Trẻ em được xếp là nữ. Kết quả ghi ở thư mục logs, "
                     "file pitch-….log.")
            else:
                hint("Giọng của bạn phát vào cuộc họp (chiều Nói): luôn một giọng duy nhất.")

        c = self._card(f)
        self._title(c, "Tốc độ & âm lượng giọng dịch")
        self.v_catch = tk.DoubleVar(value=self.cfg.catch_up)
        self._slider(c, "Đuổi kịp", self.v_catch, 1.0, 1.5, self.set_catch_up,
                     "Câu nào phải xếp hàng chờ thì đọc nhanh thêm tối đa chừng này lần. 1.0 = tắt.")
        self._slider(c, "Dịch cho bạn", self.v_vol_listen, 0.0, 2.0,
                     lambda v: self.set_voice_volume("listen", v), "Âm lượng giọng dịch chiều Nghe.", pct=True)
        self._slider(c, "Dịch vào họp", self.v_vol_speak, 0.0, 2.0,
                     lambda v: self.set_voice_volume("speak", v), "Âm lượng giọng dịch chiều Nói (người khác nghe).",
                     pct=True)

        c = self._card(f)
        self._title(c, "Giọng thật của bạn",
                    "Giọng micro đi thẳng vào cuộc họp: chế độ Giọng thật, lúc không giữ phím dịch, "
                    "hoặc khi chiều Nói không chạy. Đổi được khi đang chạy.")
        self.v_own_vol = tk.DoubleVar(value=self.cfg.own_volume)
        self._slider(c, "Âm lượng", self.v_own_vol, 0.0, 2.0, lambda v: self.set_own_voice("own_volume", v),
                     "Cộng thêm sau phần tự cân.", pct=True)
        r = self._row(c)
        self.v_own_auto = tk.BooleanVar(value=self.cfg.own_auto_level)
        self._switch(r, "Tự cân âm lượng (to ngang giọng dịch)", self.v_own_auto,
                     lambda: self.set_own_voice("own_auto_level", self.v_own_auto.get())).pack(side="left")
        r = self._row(c)
        self.v_own_room = tk.BooleanVar(value=self.cfg.own_reduce_room)
        self._switch(r, "Giảm tiếng xung quanh khi bạn không nói", self.v_own_room,
                     lambda: self.set_own_voice("own_reduce_room", self.v_own_room.get())).pack(side="left")

        c = self._card(f)
        self._title(c, "Từ khoá", "Tên người, sản phẩm, viết tắt… cách nhau bằng dấu phẩy hoặc xuống dòng (Enter). "
                                  "Giúp nhận dạng đúng hơn.")
        self.v_terms = tk.StringVar(value=self.cfg.terms)
        self.terms_box = WrapBox(c, self.v_terms, self.set_terms)
        self.terms_box.pack(fill="x", pady=(8, 0))
        ttk.Label(c, text="Thuật ngữ dịch", style="Head.TLabel").pack(anchor="w", pady=(12, 0))
        ttk.Label(c, text="Cách dịch bắt buộc, cách nhau bằng dấu phẩy hoặc xuống dòng: “nguồn = đích”. Chỉ ghi "
                          "“nguồn” để giữ nguyên không dịch. Ví dụ: rent roll, cap rate = tỷ suất vốn hoá.",
                  style="Hint.TLabel", wraplength=560, justify="left").pack(anchor="w")
        self.v_tterms = tk.StringVar(value=self.cfg.translation_terms)
        self.tterms_box = WrapBox(c, self.v_tterms, self.set_translation_terms)
        self.tterms_box.pack(fill="x", pady=(6, 0))

    # ---- Biên bản tab

    def _tab_transcripts(self, nb):
        f = self._page(nb, "Biên bản")
        c = self._card(f, pad=12)
        r = ttk.Frame(c, style="Card.TFrame")
        r.pack(fill="x")
        self.v_tr_dir = tk.StringVar(value=str(settings.transcript_dir(self.cfg)))
        ttk.Entry(r, textvariable=self.v_tr_dir, state="readonly").pack(side="left", fill="x", expand=True)
        ttk.Button(r, text="Đổi…", command=self.pick_transcript_dir).pack(side="left", padx=6)
        ttk.Button(r, text="Mở thư mục", command=self.open_transcripts).pack(side="left")
        self.tr_list = tk.Listbox(c, height=10, activestyle="none", relief="flat", highlightthickness=1,
                                  highlightbackground=BORDER, highlightcolor=ACCENT, bg="#ffffff",
                                  selectbackground=ACCENT, selectforeground="#ffffff", font=("Segoe UI", 10))
        self.tr_list.pack(fill="both", expand=True, pady=10)
        self.tr_list.bind("<Double-Button-1>", lambda _e: self.open_selected_transcript())
        r2 = ttk.Frame(c, style="Card.TFrame")
        r2.pack(fill="x")
        ttk.Button(r2, text="Mở", command=self.open_selected_transcript).pack(side="left")
        self.sum_btn = ttk.Button(r2, text="Tóm tắt biên bản", command=self.summarize_selected)
        self.sum_btn.pack(side="left", padx=6)
        ttk.Button(r2, text="Làm mới", command=self.refresh_transcripts).pack(side="right")
        ttk.Label(c, text="Tóm tắt gồm: ý chính, quyết định, việc cần làm, câu hỏi còn mở. "
                          "Chọn AI và nhập khoá ở tab Cài đặt.", style="Hint.TLabel", wraplength=560
                  ).pack(anchor="w", pady=(8, 0))
        self.refresh_transcripts()

    # ---- Cài đặt tab: keys + app behaviour

    def _tab_settings(self, nb):
        from mt.summary import PROVIDERS
        f = self._page(nb, "Cài đặt", scroll=True)
        c = self._card(f)
        self._title(c, "Phím tắt cuộc họp")
        run_msg = ttk.Label(c, text="Bấm vào nút phím rồi nhấn tổ hợp mới. Dùng được cả khi đang ở cửa sổ họp.",
                            style="Hint.TLabel", wraplength=560, justify="left")
        self.run_fields = {}
        for key, where in (("run_hotkey", "kết thúc buổi họp: lưu biên bản"),
                           ("pause_hotkey", "nghỉ giữa chừng: cùng biên bản, không tính phí"),
                           ("edit_hotkey", "kéo phụ đề, kéo góc đổi cỡ; bấm lại để khoá"),
                           ("transcript_hotkey", "bấm ngôn ngữ trên một dòng để đọc lại câu đó"),
                           ("notes_hotkey", "ghi chú của bạn, nổi trên cuộc họp; tự lưu")):
            row = self._row(c, (6, 0))
            ttk.Label(row, text=HOTKEY_LABELS[key], style="Card.TLabel", width=27).pack(side="left")
            self.run_fields[key] = HotkeyField(row, self, key, msg=run_msg)
            self.run_fields[key].pack(side="left")
            ttk.Label(row, text=where, style="Hint.TLabel").pack(side="left", padx=10)
        run_msg.pack(anchor="w", pady=(6, 0))
        self.v_tr_opacity = tk.DoubleVar(value=self.cfg.transcript_opacity)
        self._slider(c, "Độ đậm Transcript", self.v_tr_opacity, 0.3, 1.0,
                     lambda v: self.set_transcript_opacity(round(v, 2)),
                     "Khung Transcript trực tiếp; cũng chỉnh được bằng Ctrl + lăn chuột trên khung.", pct=True)
        self.v_notes_opacity = tk.DoubleVar(value=self.cfg.notes_opacity)
        self._slider(c, "Độ đậm Ghi chú", self.v_notes_opacity, 0.3, 1.0,
                     lambda v: self.set_notes_opacity(round(v, 2)),
                     "Khung Ghi chú; Ctrl + lăn chuột trên khung đổi độ đậm, Ctrl + Shift + lăn đổi cỡ chữ.", pct=True)
        c = self._card(f)
        self._title(c, "Tóm tắt biên bản", "Chọn AI viết tóm tắt, quyết định và việc cần làm từ biên bản.")
        row = self._row(c, (10, 0))
        ttk.Label(row, text="Nhà cung cấp", style="Card.TLabel", width=14).pack(side="left")
        names = {k: v[0] for k, v in PROVIDERS.items()}
        self.v_provider = tk.StringVar(value=names.get(self.cfg.summary_provider, names["anthropic"]))
        cb = ttk.Combobox(row, textvariable=self.v_provider, values=list(names.values()), state="readonly", width=24)
        cb.pack(side="left")
        row = self._row(c)
        ttk.Label(row, text="Model", style="Card.TLabel", width=14).pack(side="left")
        self.v_model = tk.StringVar(value=self.cfg.summary_model)
        e = ttk.Entry(row, textvariable=self.v_model, width=26)
        e.pack(side="left")
        self.model_hint = ttk.Label(row, text="", style="Hint.TLabel")
        self.model_hint.pack(side="left", padx=10)

        def provider_id() -> str:
            return next((k for k, n in names.items() if n == self.v_provider.get()), "anthropic")

        def show_hint():
            self.model_hint.configure(text=f"để trống = {PROVIDERS[provider_id()][2]}")

        def on_provider(_e=None):
            self._set_cfg("summary_provider", provider_id())
            show_hint()
        cb.bind("<<ComboboxSelected>>", on_provider)
        for ev in ("<FocusOut>", "<Return>"):
            e.bind(ev, lambda _e: self._set_cfg("summary_model", self.v_model.get().strip()))
        show_hint()

        c = self._card(f)
        self._title(c, "Khoá API")
        self.key_vars = {}
        for key, label, hint in (
            ("SONIOX_API_KEY", "Khoá dịch vụ dịch (bắt buộc)", "nhận dạng giọng nói, dịch, đọc giọng"),
            ("ANTHROPIC_API_KEY", "Khoá Anthropic (tuỳ chọn)", "tóm tắt, dịch lại câu họp · platform.claude.com"),
            ("OPENAI_API_KEY", "Khoá OpenAI (tuỳ chọn)", "tóm tắt, dịch lại câu họp · platform.openai.com"),
            ("GEMINI_API_KEY", "Khoá Google Gemini (tuỳ chọn)", "tóm tắt, dịch lại câu họp · aistudio.google.com"),
            ("DEEPSEEK_API_KEY", "Khoá DeepSeek (tuỳ chọn)", "tóm tắt, dịch lại câu họp · platform.deepseek.com"),
            ("OPENROUTER_API_KEY", "Khoá OpenRouter (tuỳ chọn)", "tóm tắt, dịch lại câu họp · openrouter.ai"),
        ):
            lr = self._row(c, (8, 2))
            ttk.Label(lr, text=label, style="Head.TLabel").pack(side="left")
            ttk.Label(lr, text=hint, style="Hint.TLabel").pack(side="left", padx=(10, 0))
            if key == "DEEPSEEK_API_KEY":
                ttk.Button(lr, text="Hướng dẫn", style="Tool.TButton",
                           command=self.show_deepseek_guide).pack(side="right")
            var = tk.StringVar(value=os.environ.get(key, ""))
            ttk.Entry(c, textvariable=var, show="•").pack(fill="x")
            self.key_vars[key] = var
        row = self._row(c, (12, 0))
        ttk.Button(row, text="Lưu khoá", command=self.save_keys).pack(side="left")
        ttk.Label(row, text="Lưu trong Windows Credential Manager, không ghi ra file.",
                  style="Hint.TLabel").pack(side="left", padx=10)
        c = self._card(f)
        self._title(c, "Token AI đã dùng", "Dịch trong cuộc họp (phút âm thanh), dịch lại câu họp và tóm tắt "
                                           "được đếm theo tính năng và quy ra tiền ước tính, để biết tính năng "
                                           "nào tốn nhất.")
        row = self._row(c, (8, 0))
        ttk.Button(row, text="Xem thống kê token", command=self.show_usage).pack(side="left")
        ttk.Label(row, text="Chỉ lưu số liệu trên máy này, không lưu nội dung.",
                  style="Hint.TLabel").pack(side="left", padx=10)
        c = self._card(f)
        self._title(c, "Chất lượng dịch (thử nghiệm)",
                    "Dùng để so sánh khi phụ đề dịch khó hiểu. Đổi được cả khi đang dịch.")
        self.v_fast = tk.BooleanVar(value=self.cfg.fast_finalize)
        row = self._row(c, (8, 0))
        self._switch(row, "Chốt câu nhanh khi người nói ngừng 0,3 giây (chiều Nghe)", self.v_fast,
                     lambda: self.set_fast_finalize(self.v_fast.get())).pack(side="left")
        ttk.Label(c, text="Tắt: phụ đề chậm hơn ~1–2 giây nhưng được dịch cả câu thay vì từng mẩu.",
                  style="Hint.TLabel").pack(anchor="w", padx=(42, 0))
        self.v_mishear = tk.BooleanVar(value=self.cfg.mishear_ai)
        row = self._row(c, (8, 0))
        self._switch(row, "Dịch lại bằng AI câu bị nghe nhầm ngôn ngữ", self.v_mishear,
                     lambda: self.set_mishear_ai(self.v_mishear.get())).pack(side="left")
        ttk.Label(c, text="Khi vài chữ đầu câu tiếng nước ngoài bị nghe thành ngôn ngữ đích, câu đó được gửi cho "
                          "AI nhanh nhất có khoá để dịch lại, chờ tối đa 2 giây. "
                          "Tắt: không câu họp nào được gửi cho AI.", style="Hint.TLabel",
                  wraplength=470, justify="left").pack(anchor="w", padx=(42, 0))
        self.v_debug = tk.BooleanVar(value=self.cfg.debug_log)
        row = self._row(c, (8, 0))
        self._switch(row, "Ghi log thô mỗi lần dịch", self.v_debug,
                     lambda: self.set_debug_log(self.v_debug.get())).pack(side="left")
        ttk.Button(row, text="Mở thư mục log", command=self.open_raw_logs).pack(side="right")
        ttk.Label(c, text="Lưu mọi sự kiện từ dịch vụ dịch (cả bản tạm và lúc chốt câu) để phân tích. "
                          "Có nội dung cuộc họp: xoá khi không cần.", style="Hint.TLabel",
                  wraplength=470, justify="left").pack(anchor="w", padx=(42, 0))
        self.v_audio = tk.BooleanVar(value=self.cfg.save_audio)
        row = self._row(c, (8, 0))
        self._switch(row, "Lưu file âm thanh (.wav) mỗi lần dịch", self.v_audio,
                     lambda: self.set_save_audio(self.v_audio.get())).pack(side="left")
        ttk.Label(c, text="Đúng phần âm thanh gửi đi để dịch, cùng tên với file log, để so sánh với dịch vụ "
                          "khác; và giọng dịch app đã đọc (file …-voice-….wav, chỗ không đọc là im lặng, "
                          "nên khớp giờ với file kia). Mỗi file khoảng 115 MB mỗi giờ, nằm trong thư mục log.",
                  style="Hint.TLabel",
                  wraplength=470, justify="left").pack(anchor="w", padx=(42, 0))

        c = self._card(f)
        self._title(c, "Ứng dụng")
        self.v_tray = tk.BooleanVar(value=self.cfg.close_to_tray)
        row = self._row(c, (8, 0))
        self._switch(row, "Đóng cửa sổ thì thu nhỏ xuống khay hệ thống", self.v_tray,
                     lambda: self._set_cfg("close_to_tray", self.v_tray.get())).pack(side="left")

    # ================================================================ devices / sources

    def refresh_devices(self):
        try:
            self.devices = audio.devices()
        except SystemExit as e:
            self.note(str(e), error=True)
            return
        for (name, key), (cb, var, kind) in self.dev_boxes.items():
            opts = ([NO_VOICE] if key == "voice_out" else []) + [DEFAULT] + self.devices[kind]
            cb.configure(values=opts)
            cur = getattr(getattr(self.cfg, name), key)
            if key == "voice_out" and cur == "none":
                var.set(NO_VOICE)
            elif not cur or cur == "speakers":
                var.set(DEFAULT)
            else:
                i = audio.best_match(self.devices[kind], cur)
                var.set(self.devices[kind][i] if i is not None else cur)
        self.refresh_sources()

    def refresh_sources(self):
        if getattr(self, "source_box", None) is None or not self.source_box.winfo_exists():
            return
        self._src_values = []
        if proc_capture.supported():
            self._src_values.append(("system", SRC_SYSTEM))
            apps = proc_capture.running_apps()
            cur = self.cfg.listen.source
            if cur.startswith("app:") and cur[4:] not in apps:
                apps.append(cur[4:])  # keep the saved choice even if the app is closed now
            for exe in apps:
                self._src_values.append((f"app:{exe}", f"Chỉ ứng dụng: {proc_capture.MEETING_APPS.get(exe, exe)}"))
        for cable in self._cables():
            self._src_values.append((f"cable:{cable}", SRC_CABLE + cable))
        cur = self.cfg.listen.source
        if cur.startswith("cable:") and cur not in dict(self._src_values):
            self._src_values.append((cur, SRC_CABLE + cur[6:]))  # unplugged / uninstalled now: still shown
        if not proc_capture.supported():
            self._src_values.insert(0, ("device", SRC_SPEAKERS))
        self.source_box.configure(values=[label for _, label in self._src_values])
        current = dict(self._src_values).get(self.cfg.listen.source)
        self.v_source.set(current or self._src_values[0][1])
        if current is None and self.cfg.listen.source == "device":
            # the loopback choice of older versions: the first one now ("Toàn bộ âm thanh của máy")
            self.cfg.listen.source = self._src_values[0][0]
            self.changed()
        self._show_source_hint()

    def _cables(self) -> list[str]:
        """Recording ends of virtual cables the listen direction can take the original from: not the
        cable the speak direction plays your translated voice into (the meeting would hear itself)."""
        devs = getattr(self, "devices", None) or {}
        outs = devs.get("out", [])
        i = audio.best_match(outs, self.cfg.speak.voice_out) if self.cfg.speak.voice_out else None
        speak_out = outs[i] if i is not None else self.cfg.speak.voice_out
        taken = audio.cable_key(speak_out) if is_virtual_mic(speak_out) else None
        return [m for m in devs.get("mic", [])
                if is_virtual_mic(m) and "output" in m.lower() and audio.cable_key(m) != taken]

    def _show_source_hint(self):
        """Under "Nghe từ": with a cable, where the meeting app / browser must play."""
        lbl = getattr(self, "source_hint", None)
        if lbl is None or not lbl.winfo_exists():
            return
        src = self.cfg.listen.source
        if src.startswith("cable:"):
            cable = audio.cable_input(src[6:])
            how = (f"Khi bắt đầu dịch, app tự chuyển các ứng dụng đang phát tiếng, Teams, Zoom và trình duyệt vào "
                   f"“{cable}”, trả lại loa khi dừng. Ứng dụng đã chọn hẳn một loa trong cài đặt của nó thì không "
                   f"chuyển được: Teams mới không có mục “Mặc định”, nên trong Teams (Cài đặt → Thiết bị → Loa, "
                   f"hoặc mũi tên cạnh nút Mic khi đang họp) hãy chọn loa là “{cable}”."
                   if self.cfg.cable_auto and approute.supported() else
                   f"Trong Teams (Cài đặt → Thiết bị → Loa) hoặc Bộ trộn âm lượng của Windows cho trình duyệt, chọn "
                   f"đầu ra là “{cable}”.")
            lbl.configure(text=how + " App phát lại âm thanh gốc ra nơi phát giọng dịch, với mức Giọng gốc của nó; "
                                     "Soniox luôn nhận đủ to và không bao giờ nghe lại giọng dịch.")
            lbl.pack(anchor="w", pady=(4, 0), after=self.source_box.master)
            if approute.supported():
                self.cable_auto_row.pack(fill="x", pady=(4, 0), after=lbl)
        else:
            lbl.pack_forget()
            self.cable_auto_row.pack_forget()

    def set_source(self, label: str):
        value = next(v for v, l in self._src_values if l == label)
        self.set_dir("listen", "source", value)
        self._show_source_hint()
        self._update_original(force=True)  # into / out of the cable: Windows volumes put back or set
        self._route_failed = ""
        self._update_routing(force=True)

    def set_device(self, name: str, key: str, shown: str):
        value = "none" if shown == NO_VOICE else ("speakers" if key == "voice_out" and shown == DEFAULT
                                                 else "" if shown == DEFAULT else shown)
        setattr(getattr(self.cfg, name), key, value)
        self.changed()
        self.restart_later(name)
        if (name, key) == ("speak", "voice_out"):
            self._mic_route_failed = ""
            self._update_routing(force=True)  # the apps' mic moves to the new cable, or back

    # ================================================================ running

    def ui(self, fn, *args):
        """Run fn on the Tk thread (hotkeys and tray arrive on other threads)."""
        self.events.put(("ui", fn, args))

    def _voices(self, name: str) -> str:
        """The direction's voice(s) as saved, without names Soniox would refuse (a typo saved by an
        older version must not fail the whole connection). Speak: the first only."""
        saved = self.cfg.speak_voice_name if name == "speak" else self.cfg.voice_name
        names = soniox.voice_list(saved)
        ok = [v for v in map(soniox.check_voice, names) if v]
        out = ", ".join(ok[:1] if name == "speak" else ok) or "Adrian"
        if dropped := [n for n in names if soniox.check_voice(n) is None]:
            self.note(f"Chiều {NAMES[name]}: bỏ qua giọng “{', '.join(dropped)}” (không có giọng này), "
                      f"đọc bằng {out}. Sửa ở tab Giọng dịch.", error=True)
        return out

    def plan(self, name: str) -> session.Plan:
        d = getattr(self.cfg, name)
        terms = split_terms(self.cfg.terms) or None
        tterms = parse_translation_terms(self.cfg.translation_terms) or None
        if name == "speak":
            capture, device = "mic", d.device or None
        elif d.source.startswith("cable:"):
            capture, device = "cable", d.source[6:]
        elif d.source.startswith("app:") and proc_capture.supported():
            capture, device = "app", d.source[4:]
        elif proc_capture.supported():  # "system", or "device" saved by an older version
            capture, device = "system", None
        else:  # older Windows: what the default speakers play
            capture, device = "loopback", None
        ptt = None
        if name == "speak" and d.ptt:
            key = d.ptt_key
            ptt = lambda: winutil.key_down(key)  # noqa: E731
        def gain() -> float:  # read live: the slider works while running
            g = getattr(self.cfg, name).input_volume
            if name == "listen" and capture != "cable":  # (the cable is never turned down by Windows)
                g /= max(0.1, self.orig.level)  # undo our own turning-down of the meeting app
            return g
        return session.Plan(src=d.src, dst=d.dst, capture=capture, device=device, voice_out=d.voice_out,
                            voice_name=self._voices(name),
                            terms=terms, translation_terms=tterms, live=self.live[name],
                            catch_up=self.cfg.catch_up, ptt=ptt, voice_gain=d.voice_volume, own=self.own_voice,
                            passthrough=name == "speak" and d.mode == "key",  # key up: your own voice
                            own_voice=name == "speak" and d.mode == "real",
                            capture_gain=gain, original=lambda: self._cable_level,
                            finalize_pause=FINALIZE_PAUSE if name == "listen" and self.cfg.fast_finalize else 0.0,
                            translate=d.translate or name == "speak",  # your own voice is always translated
                            diarize=name == "listen",  # the meeting: "Người 1", "Người 2" in the transcript
                            # a sentence's start heard as the target language: the AI translates it again
                            repair=self._mishear_fix if self.cfg.mishear_ai else None)

    def _mishear_fix(self, before: str, head: str, rest: str, langs: list, dst: str) -> str:
        """soniox.Repair: the AI translates a sentence whose first words were heard as the target
        language, with the fastest provider that has a key (mt/mishear.py). Runs in a worker thread."""
        from mt import mishear
        chosen = mishear.pick()
        if not chosen:
            raise RuntimeError("chưa có khoá AI nào (tab Cài đặt)")
        return mishear.fix(before, head, rest, langs, dst, *chosen)

    def _mishear_save(self, name: str, p: dict) -> dict:
        """A sentence translated again (soniox._Mishear): its audio to logs/mishear-<time>.wav (with
        Lưu file âm thanh on) and a line in logs/mishear.log (with that or Ghi log thô on), to check by
        ear whether it really was misheard. Meeting content stays off the disk unless one of those
        two is on. The payload without the audio, naming the file if any, is returned (raw log)."""
        p = dict(p)
        pcm = p.pop("pcm", b"") or b""
        if not self.cfg.save_audio:
            pcm = b""
        if not (self.cfg.save_audio or self.cfg.debug_log):
            return p
        now = time.strftime("%Y%m%d-%H%M%S")
        try:
            folder = self.raw_log_dir()
            folder.mkdir(parents=True, exist_ok=True)
            if pcm:
                import wave
                path = folder / f"mishear-{name}-{now}-{int(time.time() * 1000) % 1000:03d}.wav"
                with wave.open(str(path), "wb") as w:
                    w.setnchannels(1)
                    w.setsampwidth(2)
                    w.setframerate(soniox.IN_RATE)
                    w.writeframes(pcm)
                p["audio"] = path.name
            result = p["translation"] or f"(giữ bản dịch của Soniox: {p.get('error') or 'AI không trả lời'})"
            with (folder / "mishear.log").open("a", encoding="utf-8") as f:
                f.write(f"{now}  {NAMES[name]}  Người {p.get('speaker') or '?'}  [{','.join(p['langs'])}]  "
                        f"đầu câu “{p['head'].strip()}” + “{p['rest'].strip()}”  →  {result}  "
                        f"(Soniox: “{(p.get('soniox') or '').strip()}”)  "
                        f"({p.get('ms', 0)} ms)  {p.get('audio', '')}\n")
        except OSError as e:
            self.note(f"Không lưu được câu bị nghe nhầm: {e}", error=True)
        return p

    def _take_typed_terms(self, starting: str):
        """Keywords / translation terms typed in their box (WrapBox) are applied when it loses the
        focus; Start pressed by hotkey or right after typing comes first: they count for this start
        too, and a direction already running gets them by a restart."""
        changed = False
        for var, key in ((getattr(self, "v_terms", None), "terms"), (getattr(self, "v_tterms", None), "translation_terms")):
            if var is not None and var.get() != getattr(self.cfg, key):
                setattr(self.cfg, key, var.get())
                changed = True
        if changed:
            self.changed()
            for n in ("listen", "speak"):
                if n != starting and self.state.get(n) in ("on", "starting"):
                    self.restart_later(n)

    def _start_dir(self, name: str):
        self._take_typed_terms(name)
        self._warn_voice(name)
        self.session.api_key = os.environ.get("SONIOX_API_KEY", "")
        stamp = time.strftime("%Y%m%d-%H%M%S")  # log and recording share a name
        p = self.plan(name)
        if self.cfg.save_audio:
            try:
                folder = self.raw_log_dir()
                folder.mkdir(parents=True, exist_ok=True)
                p.record_path = str(folder / f"{name}-{stamp}.wav")
                p.voice_record_path = str(folder / f"{name}-voice-{stamp}.wav")  # only if a voice is played
            except OSError as e:
                self.note(f"Không tạo được thư mục lưu âm thanh: {e}", error=True)
        if name == "listen":
            self._close_idle_listen()  # the listen direction's own relay plays the cable on
        if name == "speak":
            self._close_idle_voice()  # the speak direction takes over the virtual cable
            # a new connection, a new utterance: what the old gate still holds is decided now, not lost
            for kind, payload in self.speak_gate.flush():  # (not k, p: p is the plan started below)
                self.overlays["speak"].feed(kind, payload)
            self.speak_gate = EchoGate(self.session.echo_guard)
        self.session.start(name, p)
        self._started_at[name] = time.monotonic()
        self._heard[name] = 0.0
        self._silence_warned[name] = False
        self.state[name] = "starting"
        self._open_raw(name, stamp)
        if self.transcript:
            d = getattr(self.cfg, name)
            self.transcript.set_langs(name, d.src, d.dst if d.translate or name == "speak" else "orig")

    def toggle_run(self):
        if self.paused:  # start / stop while paused: the meeting is over
            self.paused = False
            self._close_transcript()
            self.redraw_state()
            self._update_timer()
            return
        if not self.active:
            if not os.environ.get("SONIOX_API_KEY"):
                messagebox.showerror(APP, "Chưa có khoá dịch vụ dịch. Nhập ở tab Cài đặt.")
                return
            if not (self.cfg.listen.enabled or self.cfg.speak.enabled):
                self.note("Hãy bật ít nhất một chiều (Nghe hoặc Nói).", error=True)
                return
            self.active = True
            self._echo_warned = False
            self._run_started, self._run_elapsed = time.monotonic(), 0.0
            # always made: the live transcript window shows it; written to disk only when saving is on
            echo_check = partial(self.session.echo_guard.is_echo, whole=True)
            try:
                folder = settings.transcript_dir(self.cfg) if self.cfg.save_transcript else None
                self.transcript = Transcript(folder, echo=echo_check)
            except OSError as e:
                self.note(f"Không tạo được biên bản: {e}", error=True)
                self.transcript = Transcript(None, echo=echo_check)
            self.transcript.listeners.append(self.transcript_win.add)
            self.transcript_win.add({"note": f"Bắt đầu dịch {time.strftime('%H:%M')}", "time": time.time()})
            for n in ("listen", "speak"):
                if getattr(self.cfg, n).enabled:
                    self._start_dir(n)
        else:
            self.active = False
            self._run_elapsed = time.monotonic() - self._run_started
            self._stop_dirs()
            self._close_transcript()
            self._update_original(force=True)
        self.redraw_state()
        self._update_timer()

    def key_name(self, key: str) -> str:
        """A hotkey setting as the user reads it: its keys, or where to set it when it is off."""
        return getattr(self.cfg, key) or "nút trên cửa sổ (chưa đặt phím)"

    def _stop_dirs(self):
        for n in ("listen", "speak"):
            self._cancel_restart(n)
            self.session.stop(n)
            self._close_raw(n)

    def toggle_pause(self):
        """pause_hotkey: pause translating (connections closed, nothing billed, the meeting hears your own
        voice), and go on later in the same transcript, the timer counting on from where it stopped."""
        if self.active:
            self.active, self.paused = False, True
            self._paused_at = time.time()
            self._run_elapsed = time.monotonic() - self._run_started
            self._stop_dirs()
            if self.transcript:
                self.transcript.close()  # what is held is written now, not after the pause
            self._update_original(force=True)
            self.toast.show("ok", f"⏸ Đã tạm dừng dịch. {self.key_name('pause_hotkey')}: tiếp tục · "
                                  f"{self.key_name('run_hotkey')}: dừng hẳn.")
        elif self.paused:
            if not os.environ.get("SONIOX_API_KEY"):
                self.toast.show("error", "Chưa có khoá dịch vụ dịch: nhập ở tab Cài đặt.")
                return
            if not (self.cfg.listen.enabled or self.cfg.speak.enabled):
                self.toast.show("error", "Hãy bật ít nhất một chiều (Nghe hoặc Nói) rồi tiếp tục.")
                return
            self.active, self.paused = True, False
            self._run_started = time.monotonic() - self._run_elapsed
            if self.transcript:
                self.transcript.note(f"Tạm dừng {time.strftime('%H:%M', time.localtime(self._paused_at))}"
                                     f"–{time.strftime('%H:%M')}")
            for n in ("listen", "speak"):
                if getattr(self.cfg, n).enabled:
                    self._start_dir(n)
            self.toast.show("ok", "▶ Tiếp tục dịch.")
        else:
            self.toast.show("error", f"Chưa bắt đầu dịch: bấm {self.key_name('run_hotkey')} để bắt đầu.")
            return
        self.redraw_state()
        self._update_timer()

    def _update_timer(self):
        """Show how long the meeting has been translated (H:MM:SS), in the header and the compact bar."""
        secs = time.monotonic() - self._run_started if self.active else self._run_elapsed
        text = fmt_duration(secs) if (self.active or self._run_elapsed > 0) else ""
        key = (text, self.active, self.paused)
        if key == self._timer_text:
            return  # once a second at most, not every poll
        self._timer_text = key
        color = TEXT if self.active else MUTED
        lbl = getattr(self, "timer_lbl", None)
        if lbl is not None and lbl.winfo_exists():
            lbl.configure(text=(("⏸ " if self.paused else "⏱ ") + text) if text else "", foreground=color)
        self.compact.update_timer(text, color)

    def _close_transcript(self):
        if not self.transcript:
            return
        self.transcript.close()
        if self.transcript.path is None:
            pass  # only shown live, nothing saved
        elif self.transcript.lines == 0:
            try:
                self.transcript.path.unlink()
            except OSError:
                pass
        else:
            self.note(f"Đã lưu biên bản: {self.transcript.path.name}")
        self.transcript = None
        self.refresh_transcripts()

    def _warn_voice(self, name):
        d = getattr(self.cfg, name)
        if d.voice and d.voice_out == "none":
            self.note(f"Chiều {NAMES[name]}: đã bật Giọng dịch nhưng chưa chọn nơi phát (tab Thiết bị).", error=True)
        elif d.voice and name == "listen" and not d.translate:  # nothing is translated, so nothing to read
            self.note("Chiều Nghe: Giọng dịch đang bật nhưng Dịch đang tắt nên không có gì để đọc. Bật Dịch để nghe giọng dịch.",
                      error=True)

    def _cancel_restart(self, name: str):
        self._restart_langs_only.pop(name, None)
        if job := self._restart_jobs.pop(name, None):
            self.root.after_cancel(job)

    def restart_later(self, name: str, langs_only: bool = False):
        """Something that needs a new connection changed while running: restart that direction.
        langs_only: only its languages changed (a running direction can take those without a restart)."""
        if not (self.active and getattr(self.cfg, name).enabled):
            return
        langs_only = langs_only and self._restart_langs_only.get(name, True)  # with what already waits
        self._cancel_restart(name)

        def go():
            self._restart_jobs.pop(name, None)
            self._restart_langs_only.pop(name, None)
            if not (self.active and getattr(self.cfg, name).enabled):
                return  # stopped or switched off during the 400 ms
            self._start_dir(name)
            self.redraw_state()
        self._restart_jobs[name] = self.root.after(400, go)
        self._restart_langs_only[name] = langs_only

    # ================================================================ settings actions

    def _set_cfg(self, key, value):
        setattr(self.cfg, key, value)
        self.changed()

    def set_dir(self, name: str, key: str, value):
        d = getattr(self.cfg, name)
        if getattr(d, key) == value or value == "":
            return
        setattr(d, key, value)
        if key == "mode" and value != "real":
            d.last_mode = value  # where Ctrl+Alt+V goes back to
        if key == "enabled" and self.active:
            if value:
                self._start_dir(name)
            else:
                self._cancel_restart(name)
                self.session.stop(name)
                self._close_raw(name)
        elif key == "voice":
            self.live[name].voice = value
            if value and self.active and d.enabled:
                self._warn_voice(name)
        elif key == "captions":
            self.overlays[name].enabled = value
            self.overlays[name].render()
        elif (key in ("src", "dst") and self.active and self.session.running(name)
              and not (name == "speak" and d.mode == "real")):
            # no restart: the running direction moves to a connection in the new languages on its own
            # (soniox._Relay), the audio and the voice keep going
            # a restart asked for just before only for the languages would undo nothing, only cut; one
            # for anything else (Ctrl+Alt+V just before) still runs, in the new languages too
            if self._restart_langs_only.get(name):
                self._cancel_restart(name)
            self.live[name].langs = (d.src, d.dst)
        elif key in ("src", "dst", "source", "mode", "ptt_key", "translate"):
            self.restart_later(name, langs_only=key in ("src", "dst"))
        self.changed()
        self.redraw_state()

    _SPEED_KEY = {"listen": "tts_speed", "speak": "speak_tts_speed"}

    def _speed(self, name: str) -> float:
        """How fast the translated voice of a direction is read (each direction has its own)."""
        return getattr(self.cfg, self._SPEED_KEY[name])

    def set_speed(self, name: str, v: float):
        setattr(self.cfg, self._SPEED_KEY[name], v)
        self.live[name].tts_speed = v
        self.changed()

    def bump_speed(self, delta: float):
        """Ctrl+Alt+↑/↓: the voice you hear (Nghe), the one that falls behind the meeting."""
        v = round(min(1.3, max(0.7, self._speed("listen") + delta)), 2)
        var = getattr(self, "v_speed", {}).get("listen")
        if var is not None:
            var.set(v)
        self.set_speed("listen", v)
        self.note(f"Tốc độ đọc (Nghe): {v:.2f}×")

    def set_voice_volume(self, name: str, v: float):
        getattr(self.cfg, name).voice_volume = v
        self.session.set_voice_gain(name, v)
        self.changed()

    def set_input_volume(self, name: str, v: float):
        """How loud the captured audio (meeting / mic) reaches recognition; applies while running."""
        getattr(self.cfg, name).input_volume = min(2.0, max(0.2, v))
        self.changed()

    def _apply_own_voice(self):
        o, c = self.own_voice, self.cfg
        o.volume, o.auto_level, o.reduce_room = c.own_volume, c.own_auto_level, c.own_reduce_room

    def set_own_voice(self, key: str, value):
        """Your own voice in the meeting: volume / automatic level / room reduction, applied at once."""
        setattr(self.cfg, key, value)
        self._apply_own_voice()
        self.changed()

    def set_original_volume(self, v: float):
        self.cfg.original_volume = max(0.1, v)
        self.changed()

    def _original_match(self):
        """Which audio sessions count as the original voice."""
        src = self.cfg.listen.source
        if src.startswith("app:"):
            t, pids = self._orig_pids
            if time.monotonic() - t > 3:  # app trees change (Teams spawns processes)
                pids = volume.app_pids(src[4:])
                self._orig_pids = (time.monotonic(), pids)
            return lambda pid: pid in pids
        return lambda pid: True  # every other app (our own process is always skipped)

    def _update_original(self, force: bool = False):
        """Turn the meeting app down (always, or only while the translated voice
        speaks) and back up again. Called from poll()."""
        now = time.monotonic()
        level = 1.0
        if self.active and self.cfg.listen.enabled and self.cfg.original_volume < 0.999:
            if not self.cfg.duck_only:
                level = self.cfg.original_volume
            else:
                if self.session.speaking("listen"):
                    self._speak_seen = now
                if now - self._speak_seen < 0.6:  # short hold: no pumping between sentences
                    level = self.cfg.original_volume
        if self.cfg.listen.source.startswith("cable:"):
            # the original goes through audio.Relay: turned down there, at once and without touching
            # Windows (Soniox keeps hearing the cable at full volume). What we may have turned down
            # before (another source) is put back.
            self._cable_level = level
            level = 1.0
        changed = abs(level - self._orig_target) > 0.001
        due = now - self._orig_applied_at > 2.0
        # while turned down: new sessions appear; back up: a program closed while lowered comes back
        # later at the lowered volume (Windows remembers it), so keep putting it back
        if not (force or changed or (due and (level < 0.999 or self.orig.pending()))):
            return
        self._orig_target, self._orig_applied_at = level, now
        try:
            if level >= 0.999:
                self.orig.restore()
            else:
                self.orig.apply(level, self._original_match())
        except OSError as e:
            self.note(f"Không chỉnh được âm lượng giọng gốc: {e}", error=True)

    def _routing_wanted(self) -> str:
        """The cable the apps' sound should go into now ("": none)."""
        src = self.cfg.listen.source
        # only while the listen direction really runs: one that failed (no relay plays the cable on)
        # would leave the apps playing into a cable nobody hears
        if (self.active and not self.paused and self.cfg.listen.enabled and src.startswith("cable:")
                and self.state.get("listen") in ("starting", "on") and self.cfg.cable_auto
                and approute.supported()):
            return audio.cable_input(src[6:])
        return ""

    def _mic_routing_wanted(self) -> str:
        """The cable (its playback end, as speak.voice_out) whose recording end the meeting apps should
        use as their mic now ("": none). While translating with Nói on, paused or not: between the
        translations your own voice goes into the same cable (OwnVoice), and moving a call's mic back
        and forth would only reach the streams opened after it."""
        d = self.cfg.speak
        if ((self.active or self.paused) and d.enabled and self.cfg.mic_auto and is_virtual_mic(d.voice_out)
                and approute.supported()):
            return d.voice_out
        return ""

    def _update_routing(self, force: bool = False):
        """"Qua cáp ảo": every 2 s while translating, programs that play sound (and the meeting apps and
        browsers that run, before they play) are sent into the cable; otherwise those we sent are put
        back (a program not running now: when it runs again). With Nói into a cable, the meeting apps
        and browsers record from its other end the same way. Called from poll()."""
        if (res := self._route_result) is not None:
            self._route_result = None
            for r in res:
                self._route_done(*r)
        now = time.monotonic()
        if not force and now - self._route_at < 2.0:
            return
        if self._route_job is not None and self._route_job.is_alive():
            return  # the previous one still runs: no second one behind it
        self._route_at = now
        jobs = []
        cable = self._routing_wanted()
        if cable and self._route_failed != cable:
            jobs.append(("listen", cable, lambda: self.router.route(cable, also=proc_capture.MEETING_APPS)))
        elif not cable and self.router.pending():
            jobs.append(("listen", "", self.router.restore))
        mic = self._mic_routing_wanted()
        if mic and self._mic_route_failed != mic:
            jobs.append(("speak", mic, lambda: self.mic_router.route(approute.cable_mic(mic),
                                                                     also=proc_capture.MEETING_APPS)))
        elif not mic and self.mic_router.pending():
            jobs.append(("speak", "", self.mic_router.restore))
        if not jobs:
            return

        def run():
            out = []
            with self._route_lock:
                for kind, target, work in jobs:
                    try:
                        out.append((kind, target, work(), None))
                    except OSError as e:
                        out.append((kind, target, None, e))
            self._route_result = out
        self._route_job = threading.Thread(target=run, name="app-route", daemon=True)
        self._route_job.start()

    def _route_done(self, kind: str, cable: str, sent, error):
        """On the Tk thread: what a route / restore on the worker thread did."""
        if kind == "speak":
            if error is not None and cable:
                self._mic_route_failed = cable  # not again until the cable or the choice changes
                mic = re.sub(r"Input", "Output", cable, count=1)  # "CABLE Input" -> "CABLE Output"
                self.note(f"Không tự chuyển được micro của ứng dụng họp sang cáp ảo ({error}). Hãy tự chọn "
                          f"micro “{mic}” trong ứng dụng họp (Teams: Cài đặt → Thiết bị → Micro; trình duyệt: "
                          f"biểu tượng micro trên thanh địa chỉ).", error=True)
            elif cable and sent:
                names = ", ".join(proc_capture.MEETING_APPS.get(e, e) for e in sent)
                self.note(f"Đã chuyển micro của {names} sang cáp ảo để người khác nghe giọng dịch. Cuộc gọi "
                          f"đang diễn ra có thể cần tắt rồi bật lại micro (hoặc vào lại cuộc họp / tải lại "
                          f"trang) mới nhận.")
            return
        if error is not None:
            if cable:
                self._route_failed = cable  # not again until the cable or the choice changes
                self.note(f"Không tự chuyển được âm thanh vào cáp ({error}). Hãy tự chọn đầu ra “{cable}” cho ứng "
                          f"dụng họp / trình duyệt (Teams: Cài đặt → Thiết bị → Loa; trình duyệt: Bộ trộn âm lượng "
                          f"của Windows).", error=True)
        elif cable and sent:
            names = ", ".join(proc_capture.MEETING_APPS.get(e, e) for e in sent)
            self.note(f"Đã chuyển âm thanh của {names} vào cáp ảo. Ứng dụng đang phát dở có thể cần tạm "
                      f"dừng rồi phát lại (hoặc tải lại trang) mới vào cáp.")

    def set_cable_auto(self, on: bool):
        self._set_cfg("cable_auto", on)
        self._route_failed = ""
        self._update_routing(force=True)
        self._show_source_hint()

    def set_mic_auto(self, on: bool):
        self._set_cfg("mic_auto", on)
        self._mic_route_failed = ""
        self._update_routing(force=True)

    def set_catch_up(self, v: float):
        self.cfg.catch_up = v
        self.session.set_catch_up(v)
        self.changed()

    def set_overlay(self, name: str, key: str, value):
        setattr(getattr(self.cfg, f"{name}_overlay"), key, value)
        self.overlays[name].apply()
        o = getattr(self.cfg, f"{name}_overlay")
        if key in ("history", "layout") or (key in ("show_source", "source_scale", "font_size") and o.show_source):
            # more sentences / bilingual need more height: grow, never shrink. Back from the lines layout,
            # whose box is sized by rows, the box must hold the kept sentences again
            self.overlays[name].fit_height()
        if key == "layout":
            self._sync_layout_ui(name)
        self.changed()

    def set_bilingual(self, name: str, on: bool):
        self.set_overlay(name, "show_source", on)

    def _spin(self, name, key, var, lo, hi):
        try:
            v = max(lo, min(hi, int(var.get())))
        except (ValueError, tk.TclError):
            v = getattr(getattr(self.cfg, f"{name}_overlay"), key)
        var.set(v)
        self.set_overlay(name, key, v)

    def set_hide(self):
        try:
            self.cfg.hide_after_s = float(max(0, min(60, int(self.v_hide.get()))))
        except (ValueError, tk.TclError):
            return
        self._apply_overlay_flags()
        self.changed()

    def set_terms(self):
        if self.v_terms.get() != self.cfg.terms:
            self.cfg.terms = self.v_terms.get()
            self.changed()
            for n in ("listen", "speak"):
                self.restart_later(n)

    def set_translation_terms(self):
        if self.v_tterms.get() != self.cfg.translation_terms:
            self.cfg.translation_terms = self.v_tterms.get()
            self.changed()
            for n in ("listen", "speak"):
                self.restart_later(n)

    def set_voice_per_speaker(self):
        v = self.v_per_speaker.get()
        self.cfg.voice_per_speaker = v
        self.live["listen"].voice_per_speaker = v  # speak: only ever your one voice
        self.changed()

    def set_voice_by_gender(self):
        v = self.v_by_gender.get()
        self.cfg.voice_by_gender = v
        self.live["listen"].voice_by_gender = v
        self.changed()

    def set_overlap_voices(self):
        """Two meeting speakers' translations read at once (left / right): applies to the next sentence."""
        v = self.v_overlap.get()
        self.cfg.overlap_voices = v
        self.live["listen"].overlap = v
        self.changed()

    def set_voice_name(self, name: str = "listen"):
        """Listen takes a list (speaker 1, 2...), speak one voice. A name Soniox does not have is
        refused here, not by a failing connection later."""
        key, var = (("speak_voice_name", self.v_speak_voice_name) if name == "speak"
                    else ("voice_name", self.v_voice_name))
        names = soniox.voice_list(var.get())
        if not names:
            var.set(getattr(self.cfg, key))
            return
        if name == "speak" and len(names) > 1:
            self.note("Giọng nói chỉ dùng một giọng: hãy nhập một tên hoặc một ID.", error=True)
            return
        bad = [n for n in names if soniox.check_voice(n) is None]
        if bad:
            self.note(f"Không có giọng “{', '.join(bad)}”. Dùng tên sẵn có ({', '.join(soniox.BUILTIN_VOICES[:6])}…) "
                      "hoặc ID giọng đã clone.", error=True)
            return
        v = ", ".join(soniox.check_voice(n) for n in names)
        var.set(v)
        if v != getattr(self.cfg, key):
            setattr(self.cfg, key, v)
            self.changed()
            self.restart_later(name)
        self.note("")

    def toggle_real_voice(self):
        """Ctrl+Alt+V / the tray: between your own voice and the translating mode used before."""
        d = self.cfg.speak
        mode = d.last_mode if d.mode == "real" else "real"
        self.set_dir("speak", "mode", mode)
        if getattr(self, "v_mode", None) is not None:
            self.v_mode.set(SPEAK_MODE_LABELS[mode])
            self._show_mode()
        self.note("Cuộc họp nghe: " + ("giọng thật của bạn" if mode == "real" else
                                       f"giọng dịch ({SPEAK_MODE_LABELS[mode]})"))

    def set_quick_lang(self, i: int, code: str):
        """The language of the speak direction's i-th language key ('' = unused)."""
        self.cfg.speak.quick_langs[i] = code
        self.changed()

    def pick_speak_lang(self, i: int):
        """A language key (lang1_hotkey...): your words are translated into that slot's language from
        now on (a meeting with e.g. Korean and American people). While running nothing stops: the mic
        and the voice keep going, the words said before the key are still read in the old language."""
        d = self.cfg.speak
        code, key = d.quick_langs[i], getattr(self.cfg, LANG_HOTKEYS[i])
        if not code:
            self.toast.show("error", f"Chưa chọn ngôn ngữ cho phím {key} (tab Họp, thẻ Nói, mục “Phím đổi "
                                     "ngôn ngữ”).")
            return
        name = LANG_NAMES.get(code, code)
        if code == d.dst:
            text = f"Lời bạn đang được dịch sang {name}."
        else:
            self.set_dir("speak", "dst", code)
            if getattr(self, "v_speak_dst", None) is not None:
                self.v_speak_dst.set(lang_label(code))
            text = f"Lời bạn được dịch sang {name}."
        if d.mode == "real":
            text += " Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch."
        elif not (self.active and d.enabled):
            text += " Chiều Nói đang tắt."
        self.toast.show("ok", text)
        self.note(text)

    # ---- live transcript window (mt.transcriptwin): a line read into the meeting again

    def toggle_transcript_win(self):
        self.transcript_win.set_langs(list(self.cfg.speak.quick_langs))
        self.transcript_win.toggle()

    def _transcript_opacity_changed(self, value: float):
        """Ctrl + wheel on the window: saved, and the slider in Cài đặt follows."""
        self._set_cfg("transcript_opacity", value)
        if getattr(self, "v_tr_opacity", None) is not None:
            self.v_tr_opacity.set(value)

    def set_transcript_opacity(self, value: float):
        self._set_cfg("transcript_opacity", self.transcript_win.set_opacity(value))

    # ---- notes window (mt.noteswin): the user's own notes, on top of the meeting

    def toggle_notes_win(self):
        self.notes_win.toggle()

    def _load_notes(self) -> str:
        """The saved notes. A file that cannot be read (not UTF-8, locked) is never written over: it is
        kept under another name and the window starts empty; if it cannot even be renamed, what is typed
        now goes to a file of its own (self._notes_file)."""
        p = self._notes_file = settings.notes_path()
        try:
            return p.read_text(encoding="utf-8")
        except FileNotFoundError:
            return ""
        except (OSError, UnicodeDecodeError) as e:
            stamp = time.strftime("%Y%m%d-%H%M%S")
            aside = p.with_name(f"notes.unreadable-{stamp}.txt")
            try:
                p.replace(aside)
                where = f"đã giữ nguyên file cũ thành {aside.name}"
            except OSError:
                self._notes_file = p.with_name(f"notes-{stamp}.txt")
                where = f"ghi chú mới được lưu vào {self._notes_file.name}, file cũ không bị ghi đè"
            self.note(f"Không đọc được ghi chú ({e}): {where} (thư mục {p.parent}).", error=True)
            return ""

    def _save_notes(self, text: str) -> bool:
        """notes_win's on_text: False when the notes could not be written (it tries again later)."""
        p = getattr(self, "_notes_file", None) or settings.notes_path()
        try:
            p.parent.mkdir(parents=True, exist_ok=True)
            tmp = p.with_suffix(".tmp")
            tmp.write_text(text, encoding="utf-8")
            tmp.replace(p)  # never half a file: the old notes stay until the new ones are written
            return True
        except OSError as e:
            self.note(f"Không lưu được ghi chú ({e}): app sẽ thử lại khi bạn gõ tiếp hoặc ẩn khung.", error=True)
            return False

    def _notes_opacity_changed(self, value: float):
        """Ctrl + wheel on the window: saved, and the slider in Cài đặt follows."""
        self._set_cfg("notes_opacity", value)
        if getattr(self, "v_notes_opacity", None) is not None:
            self.v_notes_opacity.set(value)

    def set_notes_opacity(self, value: float):
        self._set_cfg("notes_opacity", self.notes_win.set_opacity(value))

    def replay_ready(self) -> tuple[bool, str]:
        """Can a line be read into the meeting now, and if not, why (in the user's words)."""
        d = self.cfg.speak
        if not (self.active and d.enabled and self.state["speak"] == "on" and self.session.running("speak")):
            return False, "Bật đường Nói để phát vào cuộc họp"
        if d.mode == "real":
            return False, "Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch rồi phát vào cuộc họp"
        if d.voice_out == "none":
            return False, "Chưa chọn nơi phát giọng dịch (tab Thiết bị), nên chưa phát được vào cuộc họp"
        return True, ""

    def _line_translation(self, entry: dict, lang: str) -> dict:
        """The line in `lang`, translated once and kept (on hover, or at the click): {"done": Event,
        "text" | "error"}. The AI gets the original, with the line's own translation as a reference."""
        key = (entry["id"], lang)
        job = self._line_cache.get(key)
        if job is not None and not job.get("error"):
            return job  # being translated, or done
        job = self._line_cache[key] = {"done": threading.Event()}
        while len(self._line_cache) > 2000:  # oldest lines first (dicts keep their order)
            self._line_cache.pop(next(iter(self._line_cache)))
        terms = parse_translation_terms(self.cfg.translation_terms) or None

        def work():
            try:
                job["text"] = linetrans.translate_line(linetrans.source_text(entry), lang, terms,
                                                       ref=linetrans.reference(entry))
            except RuntimeError as e:
                job["error"] = str(e)
            finally:
                job["done"].set()
        threading.Thread(target=work, daemon=True, name="line-translate").start()
        return job

    def _line_win(self, entry_id):
        """The window a line read again came from: the notes (a note line) or the live transcript."""
        return self.notes_win if noteswin.is_note(entry_id) else self.transcript_win

    def prefetch_line(self, entry: dict, lang: str):
        """The mouse rests on a language button of the transcript (or notes) window: translate the line into
        that language now (unless it already is in it), so the click reads it sooner (~1.4 s of AI saved)."""
        if self.replay_ready()[0] and not linetrans.ready_text(entry, lang):
            self._line_translation(entry, lang)

    def replay_line(self, entry: dict, lang: str):
        """A language button of the transcript (or notes) window: the line in that language (its own text
        when it already is, else the AI's translation, maybe made already on hover), read with the speak
        voice."""
        ok, why = self.replay_ready()
        if not ok:
            self._line_win(entry["id"]).set_enabled(False, why)
            return
        token = (next(self._replays), entry["id"], lang)
        self._line_win(entry["id"]).set_status(entry["id"], lang, "busy")
        ready = linetrans.ready_text(entry, lang)
        if ready:
            self._replay_send(token, ready)
            return
        job = self._line_translation(entry, lang)

        def work():
            job["done"].wait(linetrans.TIMEOUT_S * 2 + 2)
            if job.get("text"):
                self.ui(self._replay_send, token, job["text"])
            else:
                self.ui(self._replay_done, token, {"error": job.get("error") or "AI không trả lời kịp."})
        threading.Thread(target=work, daemon=True, name="line-replay").start()

    def _replay_send(self, token, text: str):
        ok, why = self.replay_ready()  # it may have stopped while translating
        if not ok:
            return self._replay_done(token, {"error": why})
        self._line_win(token[1]).set_status(token[1], token[2], "speaking", text)
        self.session.replay("speak", text, token[2], token)

    def _replay_done(self, token, result: dict):
        _, entry_id, lang = token
        win = self._line_win(entry_id)
        if result.get("error"):
            win.set_status(entry_id, lang, "error", ui_text(result["error"]))
            return
        win.set_status(entry_id, lang, "done", result.get("text", ""))
        if self.transcript:
            where = " (ghi chú)" if noteswin.is_note(entry_id) else ""
            self.transcript.aside(f"Phát lại {lang.upper()}{where}: {result.get('text', '')}")

    def _update_transcript_win(self):
        """Called every poll: the buttons (transcript and notes windows) follow the speak direction's state
        and languages."""
        ok, why = self.replay_ready()
        for win in (self.transcript_win, self.notes_win):
            win.set_langs(list(self.cfg.speak.quick_langs))
            win.set_enabled(ok, why or "Bật đường Nói để phát vào cuộc họp")

    def toggle_captions(self):
        show = not (self.cfg.listen_overlay.visible or self.cfg.speak_overlay.visible)
        for n in ("listen", "speak"):
            getattr(self.cfg, f"{n}_overlay").visible = show
            self.overlays[n].render()
        self.note("Phụ đề: " + ("hiện" if show else "ẩn"))
        self.changed()

    def toggle_edit(self, by_key: bool = False):
        """Caption position: drag to move, drag the corner to resize, wheel for the font; again to lock.
        by_key: from the hotkey, while you look at the meeting: a toast says which way it went."""
        on = not self.overlays["listen"].editing
        for o in self.overlays.values():
            o.set_editing(on)
        self.edit_btn.configure(text="✔  Khoá vị trí phụ đề" if on else "Chỉnh vị trí phụ đề")
        self._tray_update()
        if by_key:
            again = self.cfg.edit_hotkey or "nút “Khoá vị trí phụ đề”"
            self.toast.show("ok", f"Chỉnh vị trí phụ đề: kéo để di chuyển, kéo góc để đổi cỡ, cuộn chuột để đổi cỡ "
                                  f"chữ. Xong bấm {again} để khoá." if on else "Đã khoá vị trí phụ đề.")

    def _apply_overlay_flags(self):
        for n, o in self.overlays.items():
            o.enabled = getattr(self.cfg, n).captions
            o.hide_after = self.cfg.hide_after_s

    # ================================================================ profiles

    def switch_profile(self, name: str):
        if name == NO_PROFILE:
            self.cfg.current_profile = ""
            self.changed()
            return
        data = self.cfg.profiles.get(name)
        if data is None:
            return
        self._load_cfg(settings.apply_profile(self.cfg, data))
        self.cfg.current_profile = name
        self.note(f"Đã chuyển sang hồ sơ “{name}”.")
        self.changed()

    def _load_cfg(self, new: settings.Settings):
        """Replace all settings (profile switch) and refresh everything that shows them."""
        self.cfg = new
        for n in ("listen", "speak"):
            self.live[n].voice = getattr(new, n).voice
            self.live[n].tts_speed = self._speed(n)
            self.session.set_voice_gain(n, getattr(new, n).voice_volume)
        self.live["listen"].voice_per_speaker = new.voice_per_speaker  # speak: only ever your one voice
        self.live["listen"].voice_by_gender = new.voice_by_gender
        self.live["listen"].overlap = new.overlap_voices
        if getattr(self, "v_overlap", None) is not None:
            self.v_overlap.set(new.overlap_voices)
        self.session.set_catch_up(new.catch_up)
        self._apply_own_voice()
        for n, o in self.overlays.items():
            o.cfg = getattr(new, f"{n}_overlay")
            o.apply()
            o.fit_height()  # a profile's box may be too short for its kept sentences
        self._apply_overlay_flags()
        editing = self.overlays["listen"].editing
        self._build()
        if editing:
            self.edit_btn.configure(text="✔  Khoá vị trí phụ đề")
        self.refresh_devices()
        if self.active:
            for n in ("listen", "speak"):
                if getattr(new, n).enabled:
                    self.restart_later(n)
                else:  # same as switching the direction off by hand (set_dir)
                    self._cancel_restart(n)
                    self.session.stop(n)
                    self._close_raw(n)

    def save_profile(self):
        name = self.cfg.current_profile
        if not name:
            return self.save_profile_as()
        self.cfg.profiles[name] = settings.snapshot(self.cfg)
        self.changed()
        self.note(f"Đã lưu hồ sơ “{name}”.")

    def save_profile_as(self):
        name = simpledialog.askstring(APP, "Tên hồ sơ (ví dụ: Khách hàng Nhật, Họp nội bộ):", parent=self.root)
        name = (name or "").strip()
        if not name:
            return
        if name in self.cfg.profiles and not messagebox.askyesno(APP, f"Ghi đè hồ sơ “{name}”?"):
            return
        self.cfg.current_profile = name
        self.cfg.profiles[name] = settings.snapshot(self.cfg)
        self.profile_box.configure(values=[NO_PROFILE] + sorted(self.cfg.profiles))
        self.v_profile.set(name)
        self.changed()
        self.note(f"Đã lưu hồ sơ “{name}”.")

    def delete_profile(self):
        name = self.cfg.current_profile
        if not name or not messagebox.askyesno(APP, f"Xoá hồ sơ “{name}”? Cài đặt hiện tại vẫn giữ nguyên."):
            return
        self.cfg.profiles.pop(name, None)
        self.cfg.current_profile = ""
        self.profile_box.configure(values=[NO_PROFILE] + sorted(self.cfg.profiles))
        self.v_profile.set(NO_PROFILE)
        self.changed()

    # ================================================================ transcripts / summary

    def _transcript_files(self) -> list[Path]:
        folder = settings.transcript_dir(self.cfg)
        if not folder.exists():
            return []
        files = [p for p in folder.glob("*.md") if not p.name.endswith(".tomtat.md")]
        return sorted(files, reverse=True)[:50]

    def refresh_transcripts(self):
        if not hasattr(self, "tr_list"):
            return
        self.tr_list.delete(0, "end")
        self._tr_files = self._transcript_files()
        for p in self._tr_files:
            mark = "  ✓ đã tóm tắt" if p.with_suffix(".tomtat.md").exists() else ""
            self.tr_list.insert("end", p.stem + mark)
        if self._tr_files:
            self.tr_list.selection_set(0)

    def _selected_transcript(self) -> Path | None:
        sel = self.tr_list.curselection()
        return self._tr_files[sel[0]] if sel and sel[0] < len(self._tr_files) else None

    def open_selected_transcript(self):
        if p := self._selected_transcript():
            open_path(p)

    def open_transcripts(self):
        folder = settings.transcript_dir(self.cfg)
        folder.mkdir(parents=True, exist_ok=True)
        open_path(folder)

    def pick_transcript_dir(self):
        d = filedialog.askdirectory(initialdir=str(settings.transcript_dir(self.cfg)), parent=self.root)
        if d:
            self.cfg.transcript_dir = d
            self.v_tr_dir.set(d)
            self.changed()
            self.refresh_transcripts()

    def summarize_selected(self):
        p = self._selected_transcript()
        if not p:
            return self.note("Chưa có biên bản nào.", error=True)
        from mt.summary import PROVIDERS
        provider = self.cfg.summary_provider if self.cfg.summary_provider in PROVIDERS else "anthropic"
        pname, env, _default = PROVIDERS[provider]
        if not os.environ.get(env):
            return self.note(f"Chưa có khoá {pname}: nhập ở tab Cài đặt.", error=True)
        if self.transcript and self.transcript.path == p:
            return self.note("Biên bản này đang được ghi. Dừng dịch rồi tóm tắt.", error=True)
        self.sum_btn.configure(state="disabled", text="Đang tóm tắt…")
        self.note(f"Đang gửi biên bản cho {pname}…")

        def work():
            from mt import summary
            try:
                with usage.feature("summary"):
                    text = summary.summarize(p.read_text(encoding="utf-8"), provider=provider,
                                             model=self.cfg.summary_model)
                out = p.with_suffix(".tomtat.md")
                out.write_text(f"# Tóm tắt: {p.stem}\n\n{text}\n", encoding="utf-8")
                self.ui(self._summary_done, out, None)
            except Exception as e:  # shown to the user
                self.ui(self._summary_done, None, str(e))
        threading.Thread(target=work, daemon=True).start()

    def _summary_done(self, out: Path | None, err: str | None):
        self.sum_btn.configure(state="normal", text="Tóm tắt biên bản")
        if err:
            self.note(f"Tóm tắt lỗi: {err}", error=True)
            return
        self.note(f"Đã tóm tắt: {out.name}")
        self.refresh_transcripts()
        open_path(out)

    # ================================================================ account

    def save_keys(self):
        try:
            for key, var in self.key_vars.items():
                value = var.get().strip()
                keystore.put(key, value)
                if value:
                    os.environ[key] = value
                else:
                    os.environ.pop(key, None)
        except OSError as e:
            return self.note(f"Không lưu được khoá: {e}", error=True)
        self.note("Đã lưu khoá vào Windows Credential Manager.")

    # ================================================================ events

    def poll(self):
        try:
            while True:
                item = self.events.get_nowait()
                if item[0] == "ui":
                    item[1](*item[2])
                    continue
                self.on_event(*item)
        except queue.Empty:
            pass
        for k, p in self.speak_gate.poll():  # held speak captions, decided by now
            self.overlays["speak"].feed(k, p)
        if self.transcript:
            self.transcript.tick()  # your entries are written once checked, even in a quiet moment
        for o in self.overlays.values():
            o.tick()
        self._ptt_indicator()
        self._caption_grab()
        self._update_idle_voice()
        self._update_idle_listen()
        self._update_original()
        self._update_routing()
        self._silence_check()
        self._update_timer()
        self._update_transcript_win()
        now = time.monotonic()
        if now - self._ttk_checked > 0.5:  # ttk's hidden helper window must never show (winutil.hide_ttk_monitor)
            self._ttk_checked = now
            winutil.hide_ttk_monitor()
        self.root.after(50, self.poll)

    def _caption_grab(self):
        """Ctrl held: the captions take the mouse and can be dragged (no need for the edit mode). Not the
        Ctrl you hold to talk (push-to-talk on right Ctrl): talking must not block clicks on the meeting."""
        d = self.cfg.speak
        talk_rctrl = d.enabled and d.ptt and d.ptt_key == "RCTRL"
        on = winutil.vk_down(winutil.VK_LCONTROL) or (not talk_rctrl and winutil.vk_down(winutil.VK_RCONTROL))
        for o in self.overlays.values():
            o.set_grab(on)
        # the transcript window lets clicks through until Ctrl, but takes the mouse while it is over
        # it, so the plain wheel scrolls the history
        self.transcript_win.set_grab(on or self.transcript_win.pointer_over())

    # ---- your own voice into the meeting while the speak direction is not running

    def _idle_voice_target(self):
        """(mic, output) to pass your own voice through, or None. While the app is open and the
        speak direction is not running (not started, switched off, or failed), the meeting app,
        which listens to the virtual cable, would otherwise hear silence."""
        d = self.cfg.speak
        speak_running = self.active and d.enabled and (self.state["speak"] == "starting" or
                                                       self.session.running("speak"))
        if speak_running or not is_virtual_mic(d.voice_out):
            return None
        return (d.device or None, d.voice_out)

    def _update_idle_voice(self):
        target = self._idle_voice_target()
        if target == getattr(self, "_idle_target", None):
            return
        self._close_idle_voice()
        self._idle_target = target
        if target is None:
            return

        def open_():  # opening audio devices takes a moment: not on the UI thread
            try:
                pt = audio.Passthrough(target[0], target[1], lambda: False, own=self.own_voice)
            except (Exception, SystemExit) as e:
                self.ui(self.note, f"Không chuyển được giọng thật vào {target[1]}: {e}", True)
                return
            self.ui(self._idle_voice_opened, target, pt)
        threading.Thread(target=open_, daemon=True, name="idle-voice").start()

    def _idle_voice_opened(self, target, pt):
        if target != self._idle_target or self._idle_voice is not None:
            pt.close()  # things changed while it was opening
            return
        self._idle_voice = pt
        self.redraw_state()

    def _close_idle_voice(self):
        pt, self._idle_voice = getattr(self, "_idle_voice", None), None
        self._idle_target = None
        if pt is not None:
            pt.close()
            self.redraw_state()

    # ---- the meeting's sound to your speakers while the listen direction is not running

    def _idle_listen_target(self):
        """(cable, output) to play the meeting on, or None. Listening "Qua cáp ảo", the meeting app
        plays into the cable (Teams chosen so in its own settings stays there after we stop): while the
        app is open and the listen direction is not running (not started, paused, switched off, or
        failed), nothing would play the cable on and the meeting would be silent."""
        d = self.cfg.listen
        listen_running = self.active and d.enabled and (self.state["listen"] == "starting" or
                                                        self.session.running("listen"))
        if listen_running or not d.source.startswith("cable:"):
            return None
        return (d.source[6:], d.voice_out if d.voice_out != "none" else "speakers")

    def _update_idle_listen(self):
        target = self._idle_listen_target()
        relay = getattr(self, "_idle_relay", None)
        if target == getattr(self, "_idle_listen", None):
            now = time.monotonic()
            if relay is not None and relay.follow and now - self._idle_follow_at > 2.0 and not self._idle_following:
                self._idle_follow_at, self._idle_following = now, True

                def follow():  # COM and opening a device take a moment: not on the UI thread
                    try:
                        res = relay.follow_default()
                    except Exception as e:
                        res = ("failed", str(e))
                    self.ui(self._idle_followed, relay, res)
                threading.Thread(target=follow, daemon=True, name="idle-listen-follow").start()
            return
        self._close_idle_listen()
        self._idle_listen = target
        if target is None:
            return

        def open_():
            try:
                r = audio.Relay(target[0], target[1], lambda: 1.0)
            except (Exception, SystemExit) as e:
                self.ui(self.note, f"Không phát được tiếng cuộc họp từ cáp ảo ra loa: {e}", True)
                return
            self.ui(self._idle_listen_opened, target, r)
        threading.Thread(target=open_, daemon=True, name="idle-listen").start()

    def _idle_listen_opened(self, target, relay):
        if target != self._idle_listen or self._idle_relay is not None:
            relay.close()  # things changed while it was opening
            return
        self._idle_relay = relay
        self._idle_follow_at, self._idle_following = time.monotonic(), False
        print(f"[idle] meeting sound: {relay.names[0]} -> {relay.names[1]}", file=sys.stderr)

        def levels():  # the Volume Mixer levels on the way (COM): not on the UI thread
            try:
                notes = session.cable_level_notes(relay)
            except Exception:
                return
            for n in notes:
                self.ui(self._idle_level_note, n)
        threading.Thread(target=levels, daemon=True, name="idle-listen-levels").start()

    def _idle_level_note(self, text: str):
        """Said once per run: pausing and going on opens the cable again, the levels are the same."""
        said = self.__dict__.setdefault("_idle_levels_said", set())
        if text not in said:
            said.add(text)
            self.note(f"Nghe: {text}")

    def _idle_followed(self, relay, res):
        self._idle_following = False
        if relay is self._idle_relay and res and res[0] == "moved":
            self.note(f"Tiếng cuộc họp chuyển sang phát ra “{res[1]}” (thiết bị mặc định mới của Windows).")
            if relay.raised is not None:
                self.note(f"Âm lượng của app trên “{res[1]}” trong Volume Mixer đang ở "
                          f"{round(relay.raised * 100)}%: đã đưa về 100%.")

    def _close_idle_listen(self):
        relay, self._idle_relay = getattr(self, "_idle_relay", None), None
        self._idle_listen = None
        self._idle_following = False
        if relay is not None:
            # off the UI thread: close() waits for a follow_default() moving the output right now
            threading.Thread(target=relay.close, daemon=True, name="idle-listen-close").start()

    def _ptt_indicator(self):
        d = self.cfg.speak
        held = bool(self.active and d.enabled and d.ptt and winutil.key_down(d.ptt_key))
        if held != self._ptt_shown:
            self._ptt_shown = held
            self.redraw_state()

    def _meter(self, name: str, level: float):
        m = getattr(self, f"meter_{name}", None)
        if m is None or not m.winfo_exists():
            return
        color = SUCCESS if level < 0.85 else "#d9822b"  # orange: close to clipping
        m.coords("bar", 0, 0, int(70 * level), 10)
        m.itemconfigure("bar", fill=color if level >= SILENT_LEVEL else "#9ca3af")

    def _silence_check(self):
        """Running for a while but no sound at all: say where to look."""
        now = time.monotonic()
        for n in ("listen", "speak"):
            if (not self.active or self.state[n] != "on" or self._silence_warned[n]
                    or now - self._started_at[n] < SILENT_HINT_S or now - self._heard[n] < SILENT_HINT_S):
                continue
            self._silence_warned[n] = True
            if n == "listen":
                src = self.cfg.listen.source
                if src.startswith("cable:"):
                    self.note(f"Nghe: cáp ảo chưa có âm thanh nào. Đặt đầu ra của ứng dụng họp / trình duyệt là "
                              f"“{audio.cable_input(src[6:])}”.", error=True)
                    continue
                where = (f"ứng dụng {proc_capture.MEETING_APPS.get(src[4:], src[4:])}" if src.startswith("app:")
                         else "máy tính")
                self.note(f"Nghe: chưa nghe thấy âm thanh nào từ {where}. Có ai đang nói trong cuộc họp không? "
                          "Muốn nghe video/trình duyệt: đổi ô “Nghe từ” ở tab Thiết bị sang “Toàn bộ âm thanh "
                          "của máy”.", error=True)
            else:
                self.note("Nói: micro không có tín hiệu. Kiểm tra mục Micro của bạn ở tab Thiết bị.", error=True)

    # ---- raw event log (diagnostics)

    def raw_log_dir(self) -> Path:
        return settings.path().parent / "logs"

    def _open_raw(self, name: str, stamp: str | None = None):
        self._close_raw(name)
        if not self.cfg.debug_log:
            return
        try:
            folder = self.raw_log_dir()
            folder.mkdir(parents=True, exist_ok=True)
            stamp = stamp or time.strftime("%Y%m%d-%H%M%S")
            f = (folder / f"{name}-{stamp}.jsonl").open("w", encoding="utf-8")
        except OSError as e:
            return self.note(f"Không tạo được file log: {e}", error=True)
        d = getattr(self.cfg, name)
        p = self.plan(name)
        self._raw[name] = (f, time.monotonic())
        self._raw_write(name, "config", {"src": d.src, "dst": d.dst, "translate": p.translate,
                                         "capture": p.capture, "device": p.device,
                                         "finalize_pause": p.finalize_pause, "ptt": bool(p.ptt),
                                         "terms": p.terms, "translation_terms": p.translation_terms})

    def _pitch_log(self, name: str, kind: str, p: dict):
        """logs/pitch-<start>.log while voices are picked by gender (not only with the debug log): a
        line when a speaker's pitch moved ("pitch": compare the verdicts with who really spoke, the
        threshold with the numbers) and one per sentence read ("voice_pick": whose the sentence was
        taken to be, known from the translation's or the original's speaker label, and the voice).
        One file per app run; only the latest PITCH_LOGS_KEPT are kept."""
        if not self.cfg.voice_by_gender:
            return
        f = getattr(self, "_pitch_file", None)
        try:
            if f is None:
                folder = self.raw_log_dir()
                folder.mkdir(parents=True, exist_ok=True)
                for old in sorted(folder.glob("pitch-*.log"))[:-(PITCH_LOGS_KEPT - 1) or None]:
                    old.unlink(missing_ok=True)
                path = folder / f"pitch-{time.strftime('%Y%m%d-%H%M%S')}.log"
                f = self._pitch_file = path.open("a", encoding="utf-8")
                f.write(f"# đo:  người nói, cao độ trung vị (Hz), số khung đo, kết luận, giọng đọc "
                        f"(ghi khi cao độ đổi từ {soniox.PITCH_LOG_STEP_HZ} Hz hoặc kết luận đổi). "
                        f"Ngưỡng nam/nữ: {pitch.THRESHOLD_HZ:.0f} Hz\n"
                        f"# câu: câu được đọc, của ai (nhãn người nói lấy từ bản dịch hay câu gốc), giới tính "
                        f"theo cao độ chính câu gốc đó khi rõ (dưới {pitch.SENTENCE_MALE_HZ:.0f} Hz nam, trên "
                        f"{pitch.SENTENCE_FEMALE_HZ:.0f} Hz nữ, đủ {pitch.MIN_FRAMES} khung) hoặc theo người nói, "
                        f"giọng đọc\n")
            gender = {"m": "nam", "f": "nữ"}.get(p.get("gender"), "chưa rõ")
            who = f"Người {p['speaker']}" if p.get("speaker") else "Người ?"
            now = time.strftime("%H:%M:%S")
            if kind == "voice_pick":
                by = "bản dịch" if p.get("by") == "dst" else "câu gốc"
                text = " ".join(str(p.get("text", "")).split())
                hz = f"câu {p['hz']} Hz/{p.get('frames', 0)} khung" if p.get("hz") else "câu không đo được"
                why = "theo câu" if p.get("from") == "sentence" else "theo người nói"
                f.write(f"{now}  {NAMES[name]}  câu  {who} (nhãn theo {by})  {gender} {why} ({hz})  "
                        f"giọng {p.get('voice') or '—'}  “{text[:60]}{'…' if len(text) > 60 else ''}”\n")
            else:
                hz = f"{p['hz']} Hz" if p.get("hz") else "—"
                f.write(f"{now}  {NAMES[name]}  đo   {who}  {hz:>7}  {p.get('frames', 0):>5} khung  "
                        f"{gender:<7}  giọng {p.get('voice') or '—'}\n")
            f.flush()
        except (OSError, ValueError) as e:
            self._close_pitch_log()
            self.note(f"Không ghi được log cao độ: {e}", error=True)

    def _close_pitch_log(self):
        f, self._pitch_file = getattr(self, "_pitch_file", None), None
        if f:
            try:
                f.close()
            except OSError:
                pass

    def _raw_write(self, name: str, kind: str, payload):
        f, t0 = self._raw.get(name, (None, 0.0))
        if not f:
            return
        try:
            f.write(json.dumps({"t": round(time.monotonic() - t0, 3), "kind": kind, "text": payload},
                               ensure_ascii=False, default=str) + "\n")
            f.flush()
        except (OSError, ValueError):
            self._close_raw(name)
            self.note(f"Không ghi được log thô cho {NAMES[name]}; đã dừng ghi log.", error=True)

    def _close_raw(self, name: str):
        f, _ = self._raw.pop(name, (None, 0.0))
        if f:
            try:
                f.close()
            except OSError:
                pass

    def set_debug_log(self, on: bool):
        self._set_cfg("debug_log", on)
        for n in ("listen", "speak"):
            if not on:
                self._close_raw(n)
            elif self.active and getattr(self.cfg, n).enabled and n not in self._raw:
                self._open_raw(n)  # start logging right away, no restart needed

    def open_raw_logs(self):
        folder = self.raw_log_dir()
        folder.mkdir(parents=True, exist_ok=True)
        open_path(folder)

    def set_save_audio(self, on: bool):
        self._set_cfg("save_audio", on)
        for n in ("listen", "speak"):
            self.restart_later(n)  # the recording starts/stops with a fresh connection

    def set_mishear_ai(self, on: bool):
        self._set_cfg("mishear_ai", on)
        for n in ("listen", "speak"):
            self.restart_later(n)  # the plan's repair is set when a direction starts

    def set_fast_finalize(self, on: bool):
        self._set_cfg("fast_finalize", on)
        self.restart_later("listen")

    def on_event(self, name: str, kind: str, payload):
        if kind == "mishear":  # translated again: its audio and a line saved, then raw-logged without the audio
            payload = self._mishear_save(name, payload)
        if kind != "level" and name in self._raw:
            self._raw_write(name, kind, payload)
        if kind == "level":
            if payload >= SILENT_LEVEL:
                self._heard[name] = time.monotonic()
                if self._silence_warned[name]:  # sound is back: drop the stale warning
                    self._silence_warned[name] = False
                    self.note("")
            self._meter(name, payload)
            return
        if kind in ("src", "dst", "same", "dst_partial", "src_partial", "endpoint", "fin"):
            if name == "speak":  # the meeting heard through your mic stays off your captions
                for k, p in self.speak_gate.feed(kind, payload):
                    self.overlays[name].feed(k, p)
            else:
                self.overlays[name].feed(kind, payload)
            if self.transcript:
                self.transcript.feed(name, kind, payload)
            if self.state[name] == "starting":
                self.state[name] = "on"
                self.redraw_state()
        elif kind == "pause":  # a silence between two words: where a paragraph may end
            if self.transcript:
                self.transcript.feed(name, kind, payload)
            if name == "listen":  # (yours go through the echo gate, which has no use for it)
                self.overlays[name].feed(kind, payload)
        elif kind == "same_partial":  # the meeting speaking your language: its captions before it is final
            if name == "listen":  # (yours waits for the echo check, see speak_gate)
                self.overlays[name].feed(kind, payload)
        elif kind == "mishear":  # the transcript's line: its translation is right, its original is not
            if self.transcript:
                self.transcript.feed(name, "mishear", payload)
        elif kind == "replayed":  # a transcript line read again (or why it was not)
            self._replay_done(payload["token"], payload)
        elif kind in ("pitch", "voice_pick"):  # pitch measured / voice chosen for a sentence: logged
            self._pitch_log(name, kind, payload)
            if kind == "pitch" and name == "listen" and isinstance(payload, dict) and payload.get("speaker"):
                # a man's or a woman's voice: "Nam 2" / "Nữ 2" in the captions and the transcript
                g = payload.get("gender") if payload.get("gender") in ("m", "f") else None
                self.overlays[name].set_gender(str(payload["speaker"]), g)
                if self.transcript:
                    self.transcript.set_gender(name, str(payload["speaker"]), g)
        elif kind == "speaker":
            self.overlays[name].feed(kind, payload)
            if self.transcript:
                self.transcript.feed(name, kind, payload)
        elif kind == "dst_speaker":  # whose words the translation now arriving is (paragraph captions)
            if name == "listen":
                self.overlays[name].feed(kind, payload)
        elif kind == "span":  # when the speak direction's next words were said: the echo checks use it
            if name == "speak":
                for k, p in self.speak_gate.feed(kind, payload):
                    self.overlays[name].feed(k, p)
            if self.transcript:
                self.transcript.feed(name, kind, payload)
        elif kind == "echo":  # the mic heard the meeting from the speakers: not spoken, not written
            if not self._echo_warned:
                self._echo_warned = True
                self.note("Micro đang thu cả tiếng cuộc họp từ loa. App không đọc lại và không ghi "
                          "những câu đó vào biên bản, nhưng nên dùng tai nghe để chắc chắn.")
        elif kind == "target":  # moved to other languages (src, dst) without a restart (soniox._Relay)
            src, dst = payload
            self.overlays[name].new_connection()  # speakers are numbered anew
            if self.transcript:
                d = getattr(self.cfg, name)
                self.transcript.set_langs(name, src, dst if d.translate or name == "speak" else "orig")
        elif kind == "started":
            self.overlays[name].new_connection()  # speakers are numbered anew
            self.state[name] = "on"
            self.redraw_state()
        elif kind == "stopped":
            self._meter(name, 0.0)
            if self.state[name] != "error":
                self.state[name] = "off"
            self.redraw_state()
        elif kind == "error":  # the raw log above keeps the provider's own wording, for debugging
            self.state[name] = "error"
            self.note(f"{NAMES[name]}: {ui_text(payload)}", error=True)
            self.redraw_state()
        elif kind == "warning":
            self.note(f"{NAMES[name]}: {ui_text(payload)}")

    def _overall(self) -> str:
        if self.paused:
            return "paused"
        if any(s == "error" for s in self.state.values()):
            return "error"
        if not self.active:
            return "off"
        return "starting" if any(s == "starting" for s in self.state.values()) else "on"

    def redraw_state(self):
        labels = {"off": ("○ tắt", MUTED), "starting": ("◌ đang kết nối…", WARN),
                  "on": ("● đang chạy", SUCCESS), "error": ("● lỗi", DANGER)}
        for n in ("listen", "speak"):
            st = self.state[n] if (self.active or self.state[n] == "error") else "off"
            if not getattr(self.cfg, n).enabled and st != "error":
                st = "off"
            text, color = labels[st]
            if self.paused and getattr(self.cfg, n).enabled:
                text, color = "⏸ tạm dừng", ACCENT
            if n == "speak" and st == "on" and self.cfg.speak.ptt:
                text, color = (("🎙 đang dịch…", DANGER) if self._ptt_shown else
                               (f"● giữ {winutil.PTT_KEYS[self.cfg.speak.ptt_key][0]} để dịch", SUCCESS))
            dot = getattr(self, f"dot_{n}", None)
            if dot is not None and dot.winfo_exists():
                dot.configure(text=text, foreground=color)
            try:
                getattr(self, "_dir_ui", {}).get(n, lambda: None)()  # the card's controls follow the switches
            except tk.TclError:  # the card was rebuilt (profile change): its widgets are gone
                pass
        if getattr(self, "run_btn", None) is not None and self.run_btn.winfo_exists():
            on = self.active or self.paused
            self.run_btn.configure(text="■  Dừng dịch" if on else "▶  Bắt đầu dịch",
                                   style="Stop.TButton" if on else "Accent.TButton")
            if on:
                self.pause_btn.configure(text="▶  Tiếp tục" if self.paused else "⏸  Tạm dừng")
                self.pause_btn.pack(side="left", padx=(8, 0), after=self.run_btn)
            else:
                self.pause_btn.pack_forget()
        if getattr(self, "state_lbl", None) is not None and self.state_lbl.winfo_exists():
            overall = self._overall()
            title, color = {"off": ("Chưa chạy", MUTED), "starting": ("Đang kết nối…", WARN),
                            "on": ("Đang dịch", SUCCESS), "error": ("Có lỗi", DANGER),
                            "paused": ("Tạm dừng", ACCENT)}[overall]
            running = " + ".join(NAMES[n] for n in ("listen", "speak") if getattr(self.cfg, n).enabled)
            run, pause = self.cfg.run_hotkey, self.cfg.pause_hotkey
            sub = {"off": f"Phím tắt bắt đầu / dừng: {run}" if run else "Đặt phím bắt đầu / dừng ở tab Cài đặt",
                   "error": "Xem thông báo ở cuối cửa sổ",
                   "paused": " · ".join(t for t in (pause and f"{pause}: tiếp tục", run and f"{run}: dừng hẳn") if t)
                   or "Bấm “Tiếp tục” hoặc “Dừng dịch”"}.get(
                overall, f"Chiều đang bật: {running}")
            self.state_lbl.configure(text=title, foreground=color)
            self.state_sub.configure(text=sub)
            if overall == "on" and self.cfg.speak.enabled and self.cfg.speak.ptt and self._ptt_shown:
                title, color = "🎙 đang nói…", DANGER
            self.compact.update_state(self.active or self.paused, "● " + title if overall != "off" else title,
                                      color, self.paused)
        self._tray_update()

    def _tray_update(self):
        if self.tray:
            st = self._overall()
            tip = {"off": "đang tắt", "on": "đang dịch", "starting": "đang kết nối", "error": "có lỗi",
                   "paused": "tạm dừng"}[st]
            try:
                self.tray.set_state(st, f"{APP}: {tip}")
            except Exception:
                pass

    def note(self, text: str, error: bool = False):
        self.status.configure(text=text, foreground=DANGER if error else MUTED)
        self.root.after_idle(self._fit_window)

    def _place_right(self):
        """First position of the full window: against the right edge of the screen (the meeting stays
        readable on the left), as tall as its content needs but never taller than the screen."""
        self.root.update_idletasks()
        sw, sh = self.root.winfo_screenwidth(), self.root.winfo_screenheight()
        w = max(self.root.winfo_reqwidth(), 660)
        h = min(max(self.root.winfo_reqheight(), 780), sh - 80)
        self.root.geometry(f"{w}x{h}+{max(0, sw - w - 16)}+{max(0, (sh - h) // 2 - 20)}")

    def _fit_window(self):
        """Grow (never shrink) the window so a long status message cannot squeeze the tabs and clip a button."""
        try:
            self.root.update_idletasks()
            need = min(self.root.winfo_reqheight(), self.root.winfo_screenheight() - 80)
            if self.root.state() == "normal" and need > self.root.winfo_height() + 1:
                self.root.geometry(f"{self.root.winfo_width()}x{need}")
        except tk.TclError:
            pass

    # ================================================================ window / lifecycle

    def _on_unmap(self, e):
        """Minimize (the "–" in the title bar) turns the window into the compact bar instead of
        sending it to the taskbar."""
        if e.widget is self.root:
            self.root.after_idle(lambda: self.root.state() == "iconic" and self.enter_compact())

    def enter_compact(self):
        """Replace the full window with the small floating bar."""
        self.cfg.compact = True
        self.root.withdraw()
        self.compact.show()
        self.changed()

    def leave_compact(self):
        self.cfg.compact = False
        self.compact.hide()
        self.root.deiconify()
        self.root.lift()
        self.changed()

    def show_window(self):
        if self.cfg.compact:
            self.cfg.compact = False
            self.compact.hide()
            self.changed()
        self.root.deiconify()
        self.root.lift()
        self.root.focus_force()

    def go_background(self):
        """Hide the window and the compact bar; translation keeps running, the tray icon brings it back.
        Without a tray icon there would be no way back, so the app quits instead."""
        if not self.tray:
            return self.quit()
        self.compact.hide()
        self.root.withdraw()
        if not self.cfg.tray_hint_shown:  # once ever, not at every close: it is also in the help text
            self.cfg.tray_hint_shown = True
            self.changed()
            try:
                self.tray.icon.notify("App vẫn chạy dưới khay hệ thống. Bấm chuột phải vào biểu tượng để mở hoặc thoát.", APP)
            except Exception:
                pass

    def _set_window_icon(self):
        """Title bar and taskbar icon for every window (default= covers the Toplevels too)."""
        ico = app_icon()
        if ico.exists():
            try:
                self.root.iconbitmap(default=str(ico))
            except tk.TclError:
                pass

    def close_window(self):
        if self.cfg.close_to_tray and self.tray:
            self.go_background()
        else:
            self.quit()

    def refresh_deps(self):
        """Grey out what would have no effect now, so every control that is usable does something:
        - Nghe's translated voice needs "Dịch" and "Giọng dịch" on (voice per speaker, by gender, two voices
          at once all change how it is read);
        - a caption box's options need its "Phụ đề" on, the size of the original line needs "Song ngữ".
        Cheap and idempotent: called from changed() and after the settings window is built."""
        def ok(widget, on: bool):
            try:
                if isinstance(widget, Switch):
                    if widget.enabled != on:
                        widget.set_enabled(on)
                else:
                    widget.configure(state="normal" if on else "disabled")
            except tk.TclError:
                pass  # the settings window was rebuilt
        listen = self.cfg.listen
        reads = listen.translate and listen.voice
        per = reads and self.cfg.voice_per_speaker
        for attr, on in (("sw_overlap", reads), ("sw_per_speaker", reads), ("sw_by_gender", per)):
            if (w := getattr(self, attr, None)) is not None:
                ok(w, bool(on))
        for n, deps in getattr(self, "_cap_deps", {}).items():
            o = getattr(self.cfg, f"{n}_overlay")
            cap = getattr(self.cfg, n).captions
            for sw in deps["sw"]:
                ok(sw, cap)
            if deps["scale"] is not None:
                ok(deps["scale"], cap and o.show_source)

    def changed(self):
        self.refresh_deps()
        for n, v_op in getattr(self, "v_cap_opacity", {}).items():  # opacity also changes by Ctrl + wheel
            o = getattr(self.cfg, f"{n}_overlay").opacity
            try:
                # the slider holds the value under the pointer and saves it snapped to 0.05 (_slider_body):
                # only a change from elsewhere (Ctrl + wheel) differs from its snapped value
                if abs(round(round(v_op.get() / 0.05) * 0.05, 2) - o) > 1e-6:
                    v_op.set(o)
            except tk.TclError:
                pass
        for n in ("listen", "speak"):  # rows also change by dragging the caption box
            v = getattr(self, f"v_rows_{n}", None)
            rows = getattr(self.cfg, f"{n}_overlay").rows
            try:
                if self.root.focus_get() is getattr(self, "_layout_spins", {}).get(n, {}).get("rows"):
                    continue  # being typed in: keep what is being typed
                if v is not None and v.get() != rows:
                    v.set(rows)
            except (tk.TclError, ValueError, KeyError):  # focus_get: KeyError for some Tk popups
                pass
        if self._save_job:
            self.root.after_cancel(self._save_job)
        self._save_job = self.root.after(800, self.save)

    def save(self):
        self._save_job = None
        try:
            settings.save(self.cfg)
        except OSError as e:
            self.note(f"Không lưu được cài đặt: {e}", error=True)

    def quit(self):
        for var, key in ((getattr(self, "v_terms", None), "terms"), (getattr(self, "v_tterms", None), "translation_terms")):
            if var is not None:  # typed and closed without leaving the box: kept all the same
                setattr(self.cfg, key, var.get())
        self.transcript_win.hide()  # where it was is saved below
        self.notes_win.hide()  # the notes are written, where it was is saved below
        self.save()
        if self.active or self.paused:
            self.active = self.paused = False
            self._close_transcript()
        for n in ("listen", "speak"):
            self._close_raw(n)
        self._close_pitch_log()
        try:
            self.orig.restore()
        except OSError:
            pass
        try:  # after a route / restore still running on its worker thread
            with self._route_lock:
                self.router.restore()  # Chrome / Teams back to the speakers (one not running: at the next start)
        except OSError:
            pass
        try:
            with self._route_lock:
                self.mic_router.restore()  # and back to their own mic
        except OSError:
            pass
        if self.hotkeys:
            self.hotkeys.stop()
        self.toast.destroy()
        self.usage_win.close()
        self.transcript_win.destroy()
        self.notes_win.destroy()
        if self.tray:
            self.tray.stop()
        self._close_idle_voice()
        relay, self._idle_relay = self._idle_relay, None
        if relay is not None:
            relay.close()  # here, not on a thread: the app is about to end
        self.session.shutdown()
        for o in self.overlays.values():
            o.destroy()
        self.compact.destroy()
        self.root.destroy()

    def run(self):
        winutil.hide_ttk_monitor()  # ttk's helper window exists by now: made invisible before anything can show it
        self.root.mainloop()


def main():
    # one instance only: a second one would fight over hotkeys and devices
    if sys.platform == "win32":
        import ctypes
        ctypes.windll.kernel32.CreateMutexW(None, False, "MeetingTranslator.SingleInstance")
        if ctypes.windll.kernel32.GetLastError() == 183:  # ERROR_ALREADY_EXISTS
            ctypes.windll.user32.MessageBoxW(None, "Meeting Translator đang chạy (xem khay hệ thống).", APP, 0x40)
            return
    App().run()


if __name__ == "__main__":
    main()
