"""Small Windows helpers via ctypes: click-through windows, global hotkeys, DPI."""
from __future__ import annotations

import sys
import threading
from typing import Callable

IS_WIN = sys.platform == "win32"
if IS_WIN:
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.windll.user32
    user32.GetWindowLongW.restype = ctypes.c_long
    user32.SetWindowLongW.restype = ctypes.c_long

GWL_EXSTYLE = -20
WS_EX_LAYERED = 0x00080000
WS_EX_TRANSPARENT = 0x00000020
WS_EX_TOOLWINDOW = 0x00000080
WS_EX_NOACTIVATE = 0x08000000
WS_EX_APPWINDOW = 0x00040000
LWA_ALPHA = 0x2
SWP_NOZORDER, SWP_NOACTIVATE, SWP_FRAMECHANGED = 0x4, 0x10, 0x20
WM_HOTKEY = 0x0312
WM_QUIT = 0x0012
MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_NOREPEAT = 0x1, 0x2, 0x4, 0x4000


def dpi_aware():
    if IS_WIN:
        try:
            ctypes.windll.shcore.SetProcessDpiAwareness(1)
        except Exception:
            pass


def _hwnd(tk_window) -> int:
    return user32.GetParent(tk_window.winfo_id()) or tk_window.winfo_id()


TTK_MONITOR_CLASS = "TtkMonitorClass"
_tamed: set[int] = set()  # ttk helper windows already made invisible for good


def _tame(hwnd) -> None:
    """Make ttk's helper window invisible even when something shows it: 0x0 px, off screen,
    fully transparent, and a tool window (never on the taskbar or in Alt+Tab). It only exists to
    receive Windows' theme-change messages, which none of this affects."""
    ex = user32.GetWindowLongW(hwnd, GWL_EXSTYLE)
    user32.SetWindowLongW(hwnd, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE)
                          & ~WS_EX_APPWINDOW)
    user32.SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA)
    user32.SetWindowPos(hwnd, None, -32000, -32000, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED)
    _tamed.add(int(hwnd))


def hide_ttk_monitor() -> int:
    """Hide ttk's internal theme-change listener window ("TtkMonitorWindow") if it is showing.
    It is an empty top-level window Tk creates hidden; something (seen after a restart, and when
    starting the app from a terminal) can make it visible, and the user then gets a blank window
    beside the app. Each one is also made invisible for good (_tame) the first time it is seen.
    Returns how many were hidden."""
    if not IS_WIN:
        return 0
    import os
    me, hidden, hwnd = os.getpid(), 0, None
    user32.FindWindowExW.restype = wintypes.HWND
    user32.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]
    while True:
        hwnd = user32.FindWindowExW(None, hwnd, TTK_MONITOR_CLASS, None)
        if not hwnd:
            return hidden
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value != me:
            continue
        if int(hwnd) not in _tamed:
            _tame(hwnd)
        if user32.IsWindowVisible(hwnd):
            user32.ShowWindow(hwnd, 0)  # SW_HIDE
            hidden += 1


class TtkMonitorGuard:
    """Hides ttk's "TtkMonitorWindow" the moment it is shown (a WinEvent hook on this process),
    and prints the Python stack at that moment to stderr: the cause is not known yet (it happened
    once, starting `python app.py` from a terminal with the app in its compact bar). The hook runs on
    the thread that set it while it pumps messages, i.e. inside Tk's main loop. hide_ttk_monitor()
    polled from the app stays as the fallback."""

    def __init__(self):
        self._hook = self._proc = None
        self.hidden = 0

    def start(self):
        if not IS_WIN or self._hook is not None:
            return
        import os
        proc_type = ctypes.WINFUNCTYPE(None, wintypes.HANDLE, wintypes.DWORD, wintypes.HWND, wintypes.LONG,
                                       wintypes.LONG, wintypes.DWORD, wintypes.DWORD)
        self._proc = proc_type(self._event)
        user32.SetWinEventHook.restype = wintypes.HANDLE
        user32.SetWinEventHook.argtypes = [wintypes.DWORD, wintypes.DWORD, wintypes.HMODULE, proc_type,
                                           wintypes.DWORD, wintypes.DWORD, wintypes.DWORD]
        self._hook = user32.SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, self._proc,
                                            os.getpid(), 0, 0) or None

    def stop(self):
        if self._hook is not None:
            user32.UnhookWinEvent(wintypes.HANDLE(self._hook))
            self._hook = self._proc = None

    def _event(self, _hook, _event, hwnd, id_object, _id_child, _thread, _time):
        if not hwnd or id_object != 0:
            return
        name = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(hwnd, name, 64)
        if name.value != TTK_MONITOR_CLASS:
            return
        if int(hwnd) not in _tamed:
            _tame(hwnd)
        user32.ShowWindow(hwnd, 0)  # SW_HIDE
        self.hidden += 1
        import traceback
        print("[ttk-monitor] TtkMonitorWindow was shown; hidden again. Python stack at that moment:\n"
              + "".join(traceback.format_stack(limit=25)), file=sys.stderr, flush=True)


ttk_monitor_guard = TtkMonitorGuard()


EVENT_OBJECT_SHOW = 0x8002


def overlay_style(tk_window, click_through: bool, toolwindow: bool = True):
    """Never takes focus; optionally lets clicks pass through. toolwindow: no taskbar button and the thin
    tool caption; False keeps the normal frame (icon, minimize/maximize) like the other app windows."""
    if not IS_WIN:
        return
    hwnd = _hwnd(tk_window)
    old = user32.GetWindowLongW(hwnd, GWL_EXSTYLE)
    style = old | WS_EX_NOACTIVATE | WS_EX_LAYERED
    style = style | WS_EX_TOOLWINDOW if toolwindow else style & ~WS_EX_TOOLWINDOW
    style = style | WS_EX_TRANSPARENT if click_through else style & ~WS_EX_TRANSPARENT
    if style != old:  # called at every caption redraw: touch the window only when something changes
        user32.SetWindowLongW(hwnd, GWL_EXSTYLE, style)


def set_click_through(tk_window, on: bool):
    """Only the click-through flag: clicks and the wheel go to the window below while on. Unlike
    overlay_style the window can still be activated (it has buttons when not click-through)."""
    if not IS_WIN:
        return
    hwnd = _hwnd(tk_window)
    old = user32.GetWindowLongW(hwnd, GWL_EXSTYLE)
    style = (old | WS_EX_LAYERED | WS_EX_TRANSPARENT) if on else (old & ~WS_EX_TRANSPARENT)
    if style != old:
        user32.SetWindowLongW(hwnd, GWL_EXSTYLE, style)


def is_click_through(tk_window) -> bool:
    return IS_WIN and bool(user32.GetWindowLongW(_hwnd(tk_window), GWL_EXSTYLE) & WS_EX_TRANSPARENT)


PTT_KEYS = {  # push-to-talk keys: (label, virtual-key code)
    "RCTRL": ("Ctrl phải", 0xA3), "RALT": ("Alt phải", 0xA5), "F8": ("F8", 0x77), "F9": ("F9", 0x78),
    "PAUSE": ("Pause", 0x13), "XBUTTON1": ("Nút chuột bên (lùi)", 0x05), "XBUTTON2": ("Nút chuột bên (tiến)", 0x06),
}


VK_LCONTROL, VK_RCONTROL = 0xA2, 0xA3


def vk_down(vk: int) -> bool:
    """Whether a key (virtual-key code) is held right now, whichever app has focus."""
    return IS_WIN and bool(user32.GetAsyncKeyState(vk) & 0x8000)


def key_down(name: str) -> bool:
    """Whether a PTT key is held right now (works while another app has focus)."""
    if not IS_WIN or name not in PTT_KEYS:
        return False
    return bool(user32.GetAsyncKeyState(PTT_KEYS[name][1]) & 0x8000)


MOD_WIN = 0x8
MOD_NAMES = (("Ctrl", MOD_CONTROL), ("Alt", MOD_ALT), ("Shift", MOD_SHIFT), ("Win", MOD_WIN))
# key name in a hotkey spec ("Ctrl+Alt+Y", "F8") -> virtual-key code
VK = {"UP": 0x26, "DOWN": 0x28, "LEFT": 0x25, "RIGHT": 0x27, "SPACE": 0x20, "PAUSE": 0x13,
      "SCROLLLOCK": 0x91, "INSERT": 0x2D, "HOME": 0x24, "END": 0x23, "PAGEUP": 0x21, "PAGEDOWN": 0x22,
      **{chr(c): c for c in range(ord("A"), ord("Z") + 1)}, **{chr(c): c for c in range(ord("0"), ord("9") + 1)},
      **{f"F{n}": 0x6F + n for n in range(1, 25)}}
KEY_LABEL = {"UP": "Up", "DOWN": "Down", "LEFT": "Left", "RIGHT": "Right", "SPACE": "Space", "PAUSE": "Pause",
             "SCROLLLOCK": "ScrollLock", "INSERT": "Insert", "HOME": "Home", "END": "End", "PAGEUP": "PageUp",
             "PAGEDOWN": "PageDown"}
VK_NAME = {vk: name for name, vk in VK.items()}
# keys that can be a hotkey on their own: nobody types with them, so a global hotkey does not get in the way
SOLO_KEYS = {"PAUSE", "SCROLLLOCK", "INSERT", *(f"F{n}" for n in range(1, 25))}
MODIFIER_VKS = {0x10, 0x11, 0x12, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5}


def parse_hotkey(spec: str) -> tuple[int, int]:
    """"Ctrl+Alt+Y" / "F8" -> (MOD_* flags, virtual-key code). Raises ValueError."""
    parts = [p.strip() for p in spec.split("+") if p.strip()]
    if not parts:
        raise ValueError("empty hotkey")
    mods = 0
    for p in parts[:-1]:
        flag = next((f for n, f in MOD_NAMES if n.lower() == p.lower()), None)
        if flag is None:
            raise ValueError(f"unknown modifier: {p}")
        mods |= flag
    key = parts[-1].upper()
    if key not in VK:
        raise ValueError(f"unknown key: {parts[-1]}")
    return mods, VK[key]


def hotkey_spec(mods: int, vk: int) -> str:
    """(MOD_* flags, virtual-key code) -> "Ctrl+Alt+Y"; '' for a key a hotkey cannot use."""
    name = VK_NAME.get(vk)
    if not name:
        return ""
    return "+".join([n for n, f in MOD_NAMES if mods & f] + [KEY_LABEL.get(name, name)])


def hotkey_problem(spec: str) -> str | None:
    """Why spec cannot be a global hotkey (in the user's words), or None."""
    try:
        mods, vk = parse_hotkey(spec)
    except ValueError:
        return "Không dùng được phím này làm phím tắt."
    if not mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) and VK_NAME[vk] not in SOLO_KEYS:
        return ("Cần thêm Ctrl, Alt hoặc Win. Phím đơn chỉ dùng được F1–F24, Pause, Scroll Lock, Insert, "
                "nếu không sẽ không gõ được phím đó ở app khác.")
    return None


def mods_down() -> int:
    """MOD_* flags of the modifier keys held right now."""
    if not IS_WIN:
        return 0
    held = lambda vk: bool(user32.GetAsyncKeyState(vk) & 0x8000)  # noqa: E731
    return ((MOD_CONTROL if held(0x11) else 0) | (MOD_ALT if held(0x12) else 0)
            | (MOD_SHIFT if held(0x10) else 0) | (MOD_WIN if held(0x5B) or held(0x5C) else 0))


class Hotkeys:
    """Global hotkeys, given as specs ("Ctrl+Alt+S", "F8"). Callbacks run on a background thread."""

    def __init__(self, bindings: dict[str, Callable[[], None]]):
        self.bindings = list(bindings.items())
        self.failed: list[str] = []
        self.tid = 0
        self.ready = threading.Event()
        self.t = threading.Thread(target=self._run, daemon=True, name="hotkeys")
        if IS_WIN:
            self.t.start()
            self.ready.wait(2)

    def _run(self):
        self.tid = ctypes.windll.kernel32.GetCurrentThreadId()
        ok = {}
        for i, (spec, fn) in enumerate(self.bindings, 1):
            try:
                mods, vk = parse_hotkey(spec)
            except ValueError:
                self.failed.append(spec)
                continue
            if user32.RegisterHotKey(None, i, mods | MOD_NOREPEAT, vk):
                ok[i] = fn
            else:
                self.failed.append(spec)  # taken by another app (or by Windows)
        self.ready.set()
        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            if msg.message == WM_HOTKEY and msg.wParam in ok:
                try:
                    ok[msg.wParam]()
                except Exception as e:  # never kill the hotkey thread
                    print(f"[hotkey] {e}", file=sys.stderr)
        for i in ok:
            user32.UnregisterHotKey(None, i)

    def stop(self):
        """Ends the hotkey thread and waits until it has unregistered its keys, so registering the
        same keys again right after (a new Hotkeys) does not fail as if another app held them."""
        if IS_WIN and self.tid:
            user32.PostThreadMessageW(self.tid, WM_QUIT, 0, 0)
            if self.t.is_alive() and threading.current_thread() is not self.t:
                self.t.join(1.0)

