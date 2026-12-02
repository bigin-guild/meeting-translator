"""Per-process audio capture (WASAPI process loopback, Windows 10 build 20348+).

Two modes:
  exclude=True:  everything the PC plays EXCEPT a process tree (we exclude our own
                 process, so the translated voice is never captured back);
  exclude=False: ONLY what one process tree plays (e.g. Teams, Zoom, a browser).

Plain ctypes COM, no extra dependency. API reference:
https://learn.microsoft.com/windows/win32/api/audioclientactivationparams/
"""
from __future__ import annotations

import asyncio
import ctypes
import os
import sys
import threading
import time
from ctypes import POINTER, byref, c_void_p, wintypes
from typing import AsyncIterator

MIN_BUILD = 20348


def supported() -> bool:
    return sys.platform == "win32" and sys.getwindowsversion().build >= MIN_BUILD


# ------------------------------------------------------------------ COM plumbing

class GUID(ctypes.Structure):
    _fields_ = [("Data1", wintypes.DWORD), ("Data2", wintypes.WORD),
                ("Data3", wintypes.WORD), ("Data4", ctypes.c_ubyte * 8)]

    @classmethod
    def parse(cls, s: str) -> "GUID":
        s = s.strip("{}").replace("-", "")
        b = bytes.fromhex(s)
        return cls(int.from_bytes(b[0:4], "big"), int.from_bytes(b[4:6], "big"),
                   int.from_bytes(b[6:8], "big"), (ctypes.c_ubyte * 8)(*b[8:16]))

    def __eq__(self, o):
        return bytes(self) == bytes(o)


IID_IUnknown = GUID.parse("00000000-0000-0000-C000-000000000046")
IID_IAgileObject = GUID.parse("94ea2b94-e9cc-49e0-c0ff-ee64ca8f5b90")
IID_ICompletionHandler = GUID.parse("41D949AB-9862-444A-80F6-C261334DA5EB")
IID_IAudioClient = GUID.parse("1CB9AD4C-DBFA-4c32-B178-C2F568A703B2")
IID_IAudioCaptureClient = GUID.parse("C8ADBD64-E71E-48a0-A4DE-185C395CD317")

VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK = "VAD\\Process_Loopback"
ACTIVATION_TYPE_PROCESS_LOOPBACK = 1
LOOPBACK_INCLUDE_TREE, LOOPBACK_EXCLUDE_TREE = 0, 1
VT_BLOB = 65
AUDCLNT_SHAREMODE_SHARED = 0
AUDCLNT_STREAMFLAGS_LOOPBACK = 0x00020000
AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM = 0x80000000
AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY = 0x08000000
AUDCLNT_BUFFERFLAGS_SILENT = 0x2
S_OK, E_NOINTERFACE = 0, 0x80004002
COINIT_MULTITHREADED = 0x0


class PROCESS_LOOPBACK_PARAMS(ctypes.Structure):
    _fields_ = [("TargetProcessId", wintypes.DWORD), ("ProcessLoopbackMode", ctypes.c_int)]


class ACTIVATION_PARAMS(ctypes.Structure):
    _fields_ = [("ActivationType", ctypes.c_int), ("ProcessLoopbackParams", PROCESS_LOOPBACK_PARAMS)]


class BLOB(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.ULONG), ("pBlobData", c_void_p)]


class PROPVARIANT(ctypes.Structure):
    _fields_ = [("vt", wintypes.USHORT), ("r1", wintypes.WORD), ("r2", wintypes.WORD),
                ("r3", wintypes.WORD), ("blob", BLOB)]


class WAVEFORMATEX(ctypes.Structure):
    _fields_ = [("wFormatTag", wintypes.WORD), ("nChannels", wintypes.WORD),
                ("nSamplesPerSec", wintypes.DWORD), ("nAvgBytesPerSec", wintypes.DWORD),
                ("nBlockAlign", wintypes.WORD), ("wBitsPerSample", wintypes.WORD),
                ("cbSize", wintypes.WORD)]


HRESULT = ctypes.c_long


def _vcall(obj: c_void_p, index: int, restype, *argtypes):
    """Bind method #index of a COM object's vtable."""
    vtbl = ctypes.cast(obj, POINTER(POINTER(c_void_p))).contents
    return ctypes.WINFUNCTYPE(restype, c_void_p, *argtypes)(vtbl[index])


def _check(hr: int, what: str):
    if hr < 0:
        raise OSError(f"{what} failed: HRESULT 0x{hr & 0xFFFFFFFF:08X}")


def _release(obj):
    if obj:
        _vcall(obj, 2, wintypes.ULONG)(obj)


class _Handler:
    """A minimal COM object implementing IActivateAudioInterfaceCompletionHandler
    (+ IAgileObject, which the API requires)."""

    QI = ctypes.WINFUNCTYPE(HRESULT, c_void_p, POINTER(GUID), POINTER(c_void_p))
    REF = ctypes.WINFUNCTYPE(wintypes.ULONG, c_void_p)
    DONE = ctypes.WINFUNCTYPE(HRESULT, c_void_p, c_void_p)

    def __init__(self):
        self.done = threading.Event()
        self.op = None

        def qi(this, riid, ppv):
            if riid.contents in (IID_IUnknown, IID_IAgileObject, IID_ICompletionHandler):
                ppv[0] = this
                return S_OK
            ppv[0] = None
            return ctypes.c_long(E_NOINTERFACE - (1 << 32)).value

        def completed(this, op):
            self.op = op
            self.done.set()
            return S_OK

        # keep the callbacks alive as long as this object
        self._fns = (self.QI(qi), self.REF(lambda this: 1), self.REF(lambda this: 1), self.DONE(completed))
        self._vtbl = (c_void_p * 4)(*[ctypes.cast(f, c_void_p) for f in self._fns])
        self._obj = ctypes.pointer(ctypes.cast(self._vtbl, c_void_p))

    @property
    def ptr(self):
        return ctypes.cast(self._obj, c_void_p)


def _activate(pid: int, exclude: bool) -> c_void_p:
    """Returns an IAudioClient for the process loopback stream."""
    params = ACTIVATION_PARAMS(ACTIVATION_TYPE_PROCESS_LOOPBACK,
                               PROCESS_LOOPBACK_PARAMS(pid, LOOPBACK_EXCLUDE_TREE if exclude else LOOPBACK_INCLUDE_TREE))
    pv = PROPVARIANT(vt=VT_BLOB)
    pv.blob = BLOB(ctypes.sizeof(params), ctypes.cast(ctypes.pointer(params), c_void_p))
    handler = _Handler()
    op = c_void_p()
    fn = ctypes.WinDLL("Mmdevapi.dll").ActivateAudioInterfaceAsync
    fn.restype = HRESULT
    fn.argtypes = [wintypes.LPCWSTR, POINTER(GUID), POINTER(PROPVARIANT), c_void_p, POINTER(c_void_p)]
    _check(fn(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, byref(IID_IAudioClient), byref(pv), handler.ptr, byref(op)),
           "ActivateAudioInterfaceAsync")
    try:
        if not handler.done.wait(5):
            raise OSError("process loopback activation timed out")
        hr_act, client = HRESULT(), c_void_p()
        _check(_vcall(op, 3, HRESULT, POINTER(HRESULT), POINTER(c_void_p))(op, byref(hr_act), byref(client)),
               "GetActivateResult")
        _check(hr_act.value, "process loopback activation")
        return client
    finally:
        _release(op)


class ProcessCapture:
    """Blocking reader of PCM16 mono at `rate` from a process loopback stream."""

    def __init__(self, pid: int, exclude: bool, rate: int = 16000):
        ole = ctypes.windll.ole32
        ole.CoInitializeEx(None, COINIT_MULTITHREADED)
        self.rate = rate
        self.client = c_void_p()
        self.cap = c_void_p()
        try:
            self.client = _activate(pid, exclude)
            fmt = WAVEFORMATEX(1, 1, rate, rate * 2, 2, 16, 0)  # WAVE_FORMAT_PCM, mono, 16-bit
            flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
            init = _vcall(self.client, 3, HRESULT, ctypes.c_int, wintypes.DWORD, ctypes.c_longlong,
                          ctypes.c_longlong, POINTER(WAVEFORMATEX), c_void_p)
            _check(init(self.client, AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, byref(fmt), None), "IAudioClient.Initialize")
            _check(_vcall(self.client, 14, HRESULT, POINTER(GUID), POINTER(c_void_p))(
                self.client, byref(IID_IAudioCaptureClient), byref(self.cap)), "GetService(IAudioCaptureClient)")
            self._get = _vcall(self.cap, 3, HRESULT, POINTER(POINTER(ctypes.c_ubyte)), POINTER(ctypes.c_uint32),
                               POINTER(wintypes.DWORD), c_void_p, c_void_p)
            self._rel = _vcall(self.cap, 4, HRESULT, ctypes.c_uint32)
            self._next = _vcall(self.cap, 5, HRESULT, POINTER(ctypes.c_uint32))
            _check(_vcall(self.client, 10, HRESULT)(self.client), "IAudioClient.Start")
        except Exception:
            _release(self.cap)
            _release(self.client)
            self.cap = self.client = None
            raise

    def read(self) -> bytes:
        """Everything captured since the last call (may be empty)."""
        out = bytearray()
        n = ctypes.c_uint32()
        while True:
            _check(self._next(self.cap, byref(n)), "GetNextPacketSize")
            if n.value == 0:
                return bytes(out)
            data, frames, flags = POINTER(ctypes.c_ubyte)(), ctypes.c_uint32(), wintypes.DWORD()
            _check(self._get(self.cap, byref(data), byref(frames), byref(flags), None, None), "GetBuffer")
            size = frames.value * 2
            if flags.value & AUDCLNT_BUFFERFLAGS_SILENT or not data:
                out += b"\0" * size
            else:
                out += ctypes.string_at(data, size)
            self._rel(self.cap, frames.value)

    def close(self):
        if self.client:
            _vcall(self.client, 11, HRESULT)(self.client)  # Stop
        _release(self.cap)
        _release(self.client)
        self.cap = self.client = None


# ------------------------------------------------------------------ processes

class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD), ("th32ProcessID", wintypes.DWORD),
                ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", wintypes.DWORD),
                ("cntThreads", wintypes.DWORD), ("th32ParentProcessID", wintypes.DWORD),
                ("pcPriClassBase", ctypes.c_long), ("dwFlags", wintypes.DWORD), ("szExeFile", wintypes.WCHAR * 260)]


def processes() -> list[tuple[int, int, str]]:
    """(pid, parent pid, exe name) of running processes."""
    k32 = ctypes.windll.kernel32
    k32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    snap = k32.CreateToolhelp32Snapshot(0x2, 0)  # TH32CS_SNAPPROCESS
    out = []
    try:
        e = PROCESSENTRY32W()
        e.dwSize = ctypes.sizeof(e)
        ok = k32.Process32FirstW(snap, byref(e))
        while ok:
            out.append((e.th32ProcessID, e.th32ParentProcessID, e.szExeFile))
            ok = k32.Process32NextW(snap, byref(e))
    finally:
        k32.CloseHandle(snap)
    return out


MEETING_APPS = {
    "ms-teams.exe": "Microsoft Teams", "teams.exe": "Microsoft Teams (cũ)", "zoom.exe": "Zoom",
    "chrome.exe": "Google Chrome (Meet…)", "msedge.exe": "Microsoft Edge (Meet…)", "firefox.exe": "Firefox",
    "slack.exe": "Slack", "webexmta.exe": "Webex", "ciscocollabhost.exe": "Webex", "skype.exe": "Skype",
    "discord.exe": "Discord", "lark.exe": "Lark", "zalo.exe": "Zalo",
}


def running_apps() -> list[str]:
    """Exe names of known meeting apps that are running, then other windowed-looking apps."""
    names = {n.lower() for _, _, n in processes()}
    return sorted(n for n in MEETING_APPS if n in names)


def root_pid(exe: str) -> int | None:
    """The top process of an app's tree (Chrome/Teams spawn many children)."""
    procs = processes()
    pids = {pid: (ppid, name.lower()) for pid, ppid, name in procs}
    exe = exe.lower()
    roots = [pid for pid, (ppid, name) in pids.items() if name == exe and pids.get(ppid, (0, ""))[1] != exe]
    return min(roots) if roots else None


# ------------------------------------------------------------------ async source

POLL_S = 0.005  # how often the capture buffer is drained (see capture())


async def capture(out_rate: int, *, exclude_pid: int | None = None, app: str | None = None,
                  chunk_ms: int = 100) -> AsyncIterator[bytes]:
    """PCM16 mono at out_rate. Either everything except exclude_pid's tree (default:
    this process) or only `app` (an exe name such as 'ms-teams.exe')."""
    if app:
        pid = root_pid(app)
        if pid is None:
            raise SystemExit(f"Không thấy '{app}' đang chạy. Mở ứng dụng họp trước rồi bấm Bắt đầu.")
        exclude = False
    else:
        pid, exclude = exclude_pid or os.getpid(), True

    loop = asyncio.get_running_loop()
    q: asyncio.Queue = asyncio.Queue()
    stop = threading.Event()
    ready: list = []

    def run():
        try:
            cap = ProcessCapture(pid, exclude, out_rate)
        except Exception as e:  # report to the async side
            ready.append(e)
            loop.call_soon_threadsafe(q.put_nowait, None)
            return
        ready.append(cap)
        loop.call_soon_threadsafe(q.put_nowait, b"")
        # Poll often: Windows keeps only a few tens of ms in the process-loopback buffer (it ignores the
        # 200 ms we ask for) and drops the rest. Polling every 50 ms lost ~40% of the audio in small
        # slices, which Soniox then had to recognize. Small reads are batched into chunk_ms pieces.
        batch = out_rate * 2 * chunk_ms // 1000
        pending = bytearray()
        try:
            while not stop.is_set():
                time.sleep(POLL_S)
                pending += cap.read()
                if len(pending) >= batch:
                    loop.call_soon_threadsafe(q.put_nowait, bytes(pending))
                    pending = bytearray()
        except Exception as e:
            loop.call_soon_threadsafe(q.put_nowait, e)
        finally:
            cap.close()

    t = threading.Thread(target=run, daemon=True, name="proc-capture")
    t.start()
    try:  # stop the thread even when cancelled while waiting for it to start
        first = await q.get()
        if first is None and ready and isinstance(ready[0], Exception):
            raise SystemExit(f"Không mở được thu âm theo ứng dụng: {ready[0]}")
        what = f"app {app} (pid {pid})" if app else "toàn bộ âm thanh trừ app này"
        print(f"[audio] process loopback: {what}", file=sys.stderr)
        silence = b"\0" * (out_rate * 2 * 250 // 1000)
        while True:
            try:
                item = await asyncio.wait_for(q.get(), 0.25)
            except asyncio.TimeoutError:
                yield silence  # nothing playing: keep the stream continuous
                continue
            if isinstance(item, Exception):
                raise SystemExit(f"Thu âm theo ứng dụng bị lỗi: {item}")
            if item:
                yield item
    finally:
        stop.set()
        t.join(1.0)
