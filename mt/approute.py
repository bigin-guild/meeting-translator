"""Send other apps' sound into a virtual cable ("Qua cáp ảo"), their mic onto one (Nói), and back.

The Windows Volume Mixer lets each app have its own output device ("App volume and device
preferences"). There is no public API for it; this uses the one the Settings page and tools like
EarTrumpet use: Windows.Media.Internal.AudioPolicyConfig, SetPersistedDefaultAudioEndpoint.
Undocumented, so a Windows update may break it: every call can fail with OSError, and the app
then asks the user to set the output by hand.

The same setting exists for the input ("Input device" per app): AppRouter(flow=E_CAPTURE) gives the
meeting apps the recording end of the cable the translated voice plays into, as their mic.

What it changes:
  - only streams an app opens on the *default* device follow it. An app with a device chosen in
    its own settings (Teams: Settings -> Devices -> Speaker / Microphone) keeps that one;
  - Windows keeps it per program (exe) across restarts. So every change is written to `backup`
    first, and restore()/recover() put back what each program had before, also after a crash.

Plain ctypes COM, as mt.volume.
"""
from __future__ import annotations

import ctypes
import json
import os
import sys
from ctypes import POINTER, byref, c_void_p, wintypes

from .proc_capture import GUID, HRESULT, _check, _release, _vcall

CLSID_MMDeviceEnumerator = GUID.parse("BCDE0395-E52F-467C-8E3D-C4579291692E")
IID_IMMDeviceEnumerator = GUID.parse("A95664D2-9614-4F35-A746-DE8DB63617E6")
E_RENDER, E_CAPTURE, DEVICE_STATE_ACTIVE, CLSCTX_ALL = 0, 1, 1, 0x17
E_CONSOLE, E_MULTIMEDIA = 0, 1


class PROPERTYKEY(ctypes.Structure):
    _fields_ = [("fmtid", GUID), ("pid", wintypes.DWORD)]


PKEY_Device_FriendlyName = PROPERTYKEY(GUID.parse("a45c254e-df1c-4efd-8020-67d146a850e0"), 14)
VT_LPWSTR = 31

# the interface changed in build 21390 (Windows 11); its methods kept their places
IID_FACTORY_OLD = GUID.parse("2a59116d-6c4f-45e0-a74f-707e3fef9258")
IID_FACTORY_NEW = GUID.parse("ab3d4648-e242-459f-b02f-541c70306324")
# IInspectable's 6 methods, then 19 others (events, volume groups, chat app) before these
SET_PERSISTED, GET_PERSISTED = 25, 26
MMDEVAPI_TOKEN = "\\\\?\\SWD#MMDEVAPI#"
DEVINTERFACE = {E_RENDER: "#{e6327cad-dcec-4949-ae8a-991e976a79d2}",   # KSCATEGORY_RENDER
                E_CAPTURE: "#{2eef81be-33fa-4800-9670-1cd474972c3f}"}  # KSCATEGORY_CAPTURE


def supported() -> bool:
    return sys.platform == "win32" and sys.getwindowsversion().build >= 17134  # 1803: per-app devices


def _com_init():
    from .audio import com_init
    com_init()


def _hstring(text: str | None) -> c_void_p:
    """An HSTRING (None: the null one, which means "the default device")."""
    h = c_void_p()
    if text:
        _check(ctypes.windll.combase.WindowsCreateString(ctypes.c_wchar_p(text), len(text), byref(h)),
               "WindowsCreateString")
    return h


def _hstring_text(h: c_void_p) -> str:
    if not h:
        return ""
    cb = ctypes.windll.combase
    cb.WindowsGetStringRawBuffer.restype = ctypes.c_wchar_p
    n = wintypes.UINT()
    text = cb.WindowsGetStringRawBuffer(h, byref(n)) or ""
    return text[: n.value]


def _free_hstring(h: c_void_p):
    if h:
        ctypes.windll.combase.WindowsDeleteString(h)


def endpoints(flow: int = E_RENDER) -> dict[str, str]:
    """Friendly name -> endpoint id ("{0.0.0.00000000}.{guid}") of every active output device (flow
    E_CAPTURE: input device). The names are the ones PortAudio (mt.audio.devices) shows."""
    _com_init()
    ole = ctypes.windll.ole32
    enum, coll = c_void_p(), c_void_p()
    out: dict[str, str] = {}
    _check(ole.CoCreateInstance(byref(CLSID_MMDeviceEnumerator), None, CLSCTX_ALL,
                                byref(IID_IMMDeviceEnumerator), byref(enum)), "CoCreateInstance")
    try:
        _check(_vcall(enum, 3, HRESULT, ctypes.c_int, wintypes.DWORD, POINTER(c_void_p))(
            enum, flow, DEVICE_STATE_ACTIVE, byref(coll)), "EnumAudioEndpoints")
        n = wintypes.UINT()
        _check(_vcall(coll, 3, HRESULT, POINTER(wintypes.UINT))(coll, byref(n)), "GetCount")
        for i in range(n.value):
            dev, store = c_void_p(), c_void_p()
            pid = ctypes.c_wchar_p()
            try:
                _check(_vcall(coll, 4, HRESULT, wintypes.UINT, POINTER(c_void_p))(coll, i, byref(dev)), "Item")
                _check(_vcall(dev, 5, HRESULT, POINTER(ctypes.c_wchar_p))(dev, byref(pid)), "GetId")
                dev_id = pid.value or ""
                ole.CoTaskMemFree(pid)
                if name := _friendly_name(dev):
                    out[name] = dev_id
            except OSError:
                continue  # a device can vanish while we look at it
            finally:
                _release(dev)
    finally:
        _release(coll)
        _release(enum)
    return out


def _friendly_name(dev: c_void_p) -> str:
    """An IMMDevice's name as PortAudio shows it ("Headphones (MDR-XB950B1)"); "" if it has none."""
    ole = ctypes.windll.ole32
    store = c_void_p()
    try:
        _check(_vcall(dev, 4, HRESULT, wintypes.DWORD, POINTER(c_void_p))(dev, 0, byref(store)),
               "OpenPropertyStore")
        var = (ctypes.c_byte * 24)()  # PROPVARIANT: vt at 0, the string pointer at 8
        _check(_vcall(store, 5, HRESULT, POINTER(PROPERTYKEY), c_void_p)(
            store, byref(PKEY_Device_FriendlyName), var), "GetValue")
        name = ""
        if ctypes.c_ushort.from_buffer(var, 0).value == VT_LPWSTR:
            name = ctypes.wstring_at(c_void_p.from_buffer(var, 8).value)
        ole.PropVariantClear(var)
        return name
    finally:
        _release(store)


def default_device(flow: int = E_RENDER) -> str:
    """The name of the Windows default output device now (E_CAPTURE: input), "" if there is none.
    Asked of Windows each time: PortAudio reads the default once, when it starts, and keeps it."""
    _com_init()
    ole = ctypes.windll.ole32
    enum, dev = c_void_p(), c_void_p()
    _check(ole.CoCreateInstance(byref(CLSID_MMDeviceEnumerator), None, CLSCTX_ALL,
                                byref(IID_IMMDeviceEnumerator), byref(enum)), "CoCreateInstance")
    try:
        hr = _vcall(enum, 4, HRESULT, ctypes.c_int, ctypes.c_int, POINTER(c_void_p))(
            enum, flow, E_MULTIMEDIA, byref(dev))
        if hr != 0:
            return ""  # E_NOTFOUND: no device of that kind at all
        return _friendly_name(dev)
    finally:
        _release(dev)
        _release(enum)


def endpoint_id(name: str, flow: int = E_RENDER) -> str:
    """The endpoint id of the output (input) device called `name` (exact, else the first containing it)."""
    eps = endpoints(flow)
    if name in eps:
        return eps[name]
    for n, i in eps.items():
        if name.lower() in n.lower():
            return i
    raise OSError(f"không thấy thiết bị {'thu' if flow == E_CAPTURE else 'phát'} “{name}”")


def cable_mic(play_end: str) -> str:
    """The recording end of the cable whose playback end is `play_end`, a saved spec such as "CABLE
    Input": "CABLE Output (VB-Audio Virtual Cable)", the mic a meeting app must use to hear what is
    played into it. Both ends share their name but for Input / Output (audio.cable_key)."""
    from .audio import best_match, cable_key
    outs = list(endpoints(E_RENDER))
    i = best_match(outs, play_end)
    key = cable_key(outs[i] if i is not None else play_end)
    mics = list(endpoints(E_CAPTURE))
    for name in mics:
        if cable_key(name) == key:
            return name
    raise OSError(f"không thấy đầu thu (micro) của cáp “{play_end}”")


def _factory() -> c_void_p:
    _com_init()
    cls = "Windows.Media.Internal.AudioPolicyConfig"
    h = _hstring(cls)
    try:
        f = c_void_p()
        iid = IID_FACTORY_NEW if sys.getwindowsversion().build >= 21390 else IID_FACTORY_OLD
        _check(ctypes.windll.combase.RoGetActivationFactory(h, byref(iid), byref(f)), "RoGetActivationFactory")
        return f
    finally:
        _free_hstring(h)


def _full_id(dev_id: str, flow: int = E_RENDER) -> str:
    return f"{MMDEVAPI_TOKEN}{dev_id}{DEVINTERFACE[flow]}"


def _short_id(full: str) -> str:
    """"\\\\?\\SWD#MMDEVAPI#{id}#{iface}" -> "{id}" ("" stays "": the default device)."""
    if full.startswith(MMDEVAPI_TOKEN):
        full = full[len(MMDEVAPI_TOKEN):]
    return full.split("#", 1)[0]


def get_output(pid: int, flow: int = E_RENDER) -> str:
    """The endpoint id process `pid`'s program is sent to (E_CAPTURE: records from; "": the default
    device)."""
    f = _factory()
    try:
        h = c_void_p()
        _check(_vcall(f, GET_PERSISTED, HRESULT, wintypes.UINT, ctypes.c_int, ctypes.c_int, POINTER(c_void_p))(
            f, pid, flow, E_MULTIMEDIA, byref(h)), "GetPersistedDefaultAudioEndpoint")
        try:
            return _short_id(_hstring_text(h))
        finally:
            _free_hstring(h)
    finally:
        _release(f)


def set_output(pid: int, dev_id: str, flow: int = E_RENDER):
    """Send process `pid`'s program to endpoint dev_id (E_CAPTURE: record from it; "" = back to the
    default device)."""
    f = _factory()
    try:
        h = _hstring(_full_id(dev_id, flow) if dev_id else None)
        try:
            fn = _vcall(f, SET_PERSISTED, HRESULT, wintypes.UINT, ctypes.c_int, ctypes.c_int, c_void_p)
            for role in (E_MULTIMEDIA, E_CONSOLE):
                _check(fn(f, pid, flow, role, h), "SetPersistedDefaultAudioEndpoint")
        finally:
            _free_hstring(h)
    finally:
        _release(f)


class AppRouter:
    """Sends the apps that play sound into one output device (the cable), and puts each program back
    where it was. Programs are keyed by exe name; a change is written to `backup` before it is made,
    so a crash never leaves Teams or Chrome playing into a cable nobody listens to (recover()).

    route() is called every few seconds while it should apply: programs that start playing later are
    sent too. restore() puts back the ones it can; a program not running now is put back the next
    time it runs (pending()).

    flow=E_CAPTURE does the same for the input: the programs record from the device (a cable's
    recording end). `only`: the programs it may change (None: any), e.g. just the meeting apps, so a
    recorder or a dictation tool keeps the real mic."""

    def __init__(self, backup=None, own_exe: str | None = None, flow: int = E_RENDER, only=None):
        self.backup = backup
        self.flow = flow
        self.only = {e.lower() for e in only} if only is not None else None
        self.saved: dict[str, str] = {}  # exe -> endpoint id it had before ("" = the default device)
        self.target = ""                 # endpoint id we send them to
        self.own_exe = (own_exe or os.path.basename(sys.executable)).lower()

    def pending(self) -> bool:
        return bool(self.saved)

    def _write(self):
        if not self.backup:
            return
        try:
            if self.saved:
                self.backup.write_text(json.dumps({"target": self.target, "saved": self.saved}), encoding="utf-8")
            elif self.backup.exists():
                self.backup.unlink()
        except OSError:
            pass

    def _pids(self, exe: str) -> list[int]:
        """Running processes of exactly this program (Windows keeps the setting per program, so a
        child of another name, e.g. msedgewebview2.exe under Teams, is its own entry)."""
        from .proc_capture import processes
        return [pid for pid, _, name in processes() if name.lower() == exe and pid != os.getpid()]

    def _allowed(self, exe: str) -> bool:
        return exe != self.own_exe and (self.only is None or exe in self.only)

    def _playing(self) -> dict[str, list[int]]:
        """exe -> pids of the programs with an audio session now (not ours, not system sounds): playing,
        or for E_CAPTURE recording."""
        from .proc_capture import processes
        from .volume import capture_sessions, sessions, _release as release
        pids = set()
        for pid, vol in (capture_sessions() if self.flow == E_CAPTURE else sessions()):
            pids.add(pid)
            release(vol)
        names = {pid: name.lower() for pid, _, name in processes()}
        out: dict[str, list[int]] = {}
        for pid in pids:
            exe = names.get(pid)
            if exe and self._allowed(exe) and pid != os.getpid():
                out.setdefault(exe, []).append(pid)
        return out

    def route(self, device_name: str, also=()) -> list[str]:
        """Send every program playing sound to device_name, and the running ones of `also` (meeting
        apps, browsers) before they play: Windows moves only streams opened after the change, so a
        call or a video started later goes straight into the cable. Returns the exes sent this time.
        Another device than at the last call: the programs already sent move to it."""
        target = endpoint_id(device_name, self.flow)
        if target != self.target and self.saved:
            self.target = target
            self._write()
            for exe in self.saved:
                for pid in self._pids(exe):
                    try:
                        set_output(pid, target, self.flow)
                    except OSError:
                        pass  # a process of the tree without audio: the others carry it
        self.target = target
        playing = self._playing()
        apps = dict(playing)
        for exe in also:
            exe = exe.lower()
            if exe not in apps and exe not in self.saved and self._allowed(exe):
                if pids := self._pids(exe):
                    apps[exe] = pids
        sent, error = [], None
        for exe, pids in apps.items():
            if exe in self.saved:
                continue  # already sent (and what it had before is kept)
            # Windows refuses (E_INVALIDARG) the processes of a program it has no audio entry for yet,
            # e.g. Chrome or Zalo before they play: skipped now, sent on a later call once they play
            before = None
            for pid in pids:
                try:
                    before = get_output(pid, self.flow)
                    break
                except OSError as e:
                    error = error or (e if exe in playing else None)
            if before is None:
                continue
            self.saved[exe] = before
            self._write()  # before the change: a crash right after can still put it back
            ok = False
            for pid in pids:
                try:
                    set_output(pid, self.target, self.flow)
                    ok = True
                except OSError as e:  # a process of the tree without audio: the others carry it
                    if exe in playing:
                        error = error or e
            if ok:
                sent.append(exe)
            else:
                del self.saved[exe]
                self._write()
        if error is not None and not sent:
            raise error  # not one program playing sound could be sent: the API does not work here
        return sent

    def restore(self) -> list[str]:
        """Put back every program we sent that is running now; returns the exes put back."""
        if not self.saved:
            return []
        back = []
        for exe, before in list(self.saved.items()):
            pids = self._pids(exe)
            if not pids:
                continue  # not running: put back when it runs again
            for pid in pids:
                try:
                    set_output(pid, before, self.flow)
                except OSError:
                    pass  # a process of the tree that has no audio: the others carry it
            del self.saved[exe]
            back.append(exe)
        self._write()
        return back

    def recover(self):
        """Put back what a previous run that did not stop cleanly left sent into the cable."""
        if not (self.backup and self.backup.exists()):
            return
        try:
            data = json.loads(self.backup.read_text(encoding="utf-8"))
            self.saved = {str(k).lower(): str(v) for k, v in dict(data.get("saved", {})).items()}
            self.target = str(data.get("target", ""))
        except (OSError, ValueError, AttributeError):
            self.saved = {}
        self.restore()
